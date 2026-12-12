use super::confirm::ConfirmState;
use super::disks::refresh_disks_summary;
use super::symlinks::{refresh_custom_links, refresh_symlinks_roots};
use super::watchers::{refresh_watchers, sync_watcher};
use crate::db::{tx_kind, tx_status, ui_action_kind, Db};
use crate::engine::history::{
    find_codependent_txs, find_codependent_ui_history, list_tx_summaries, undo_tx_plan,
    undo_ui_history_plan,
};
use crate::watcher::{DebouncedWatcher, SuppressionSet};
use crate::{AppWindow, HistoryTxItem, HistoryUiItem};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

pub(crate) fn refresh_history(ui: &AppWindow, db: &Db) {
    let tx_items: Vec<HistoryTxItem> = list_tx_summaries(db, 100)
        .unwrap_or_default()
        .into_iter()
        .map(|t| {
            let kind_text = match t.kind {
                tx_kind::MOVE_AND_LINK => "Move & Link",
                tx_kind::MOVE_ONLY => "Move only",
                tx_kind::RESTORE_LINK => "Restore link",
                tx_kind::AUTO_SORT => "Auto-sort",
                _ => "Transaction",
            };
            let (status_kind, status_text) = match t.status {
                tx_status::COMMITTED => ("committed", "Committed"),
                tx_status::ROLLED_BACK => ("rolled_back", "Rolled back"),
                tx_status::FAILED => ("failed", "Failed"),
                _ => ("pending", "Pending"),
            };
            HistoryTxItem {
                id: t.id as i32,
                kind_text: kind_text.into(),
                status_text: status_text.into(),
                status_kind: status_kind.into(),
                src_path: t.src_path.into(),
                dst_path: t.dst_path.into(),
                time_text: format_unix_utc(t.ts).into(),
                can_undo: t.can_undo,
            }
        })
        .collect();
    ui.set_history_tx_items(ModelRc::from(Rc::new(VecModel::from(tx_items))));

    let ui_items: Vec<HistoryUiItem> = db
        .list_ui_history(150)
        .unwrap_or_default()
        .into_iter()
        .map(|e| HistoryUiItem {
            id: e.id as i32,
            action_text: ui_action_label(e.action_kind).into(),
            summary: e.summary.into(),
            target_path: e.target_path.into(),
            time_text: format_unix_utc(e.ts).into(),
            reverted: e.reverted,
            can_undo: !e.reverted,
        })
        .collect();
    ui.set_history_ui_items(ModelRc::from(Rc::new(VecModel::from(ui_items))));
}

pub(crate) fn bind_history_callbacks(
    ui: &AppWindow,
    db_path: std::path::PathBuf,
    active_watcher: Arc<Mutex<Option<DebouncedWatcher>>>,
    suppression: SuppressionSet,
    confirm: ConfirmState,
) {
    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_history_refresh_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if let Ok(db) = Db::open(&db_p) {
            refresh_history(&ui, &db);
            refresh_disks_summary(&ui, &db);
            ui.set_history_status_message("History refreshed.".into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    let confirm_tx = confirm.clone();
    ui.on_history_undo_tx_requested(move |tx_id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_history_status_message("Failed to open database.".into());
            return;
        };
        let plan = match find_codependent_txs(&db, tx_id as i64) {
            Ok(p) => p,
            Err(err) => {
                ui.set_history_status_message(format!("Cannot undo #{tx_id}: {err}").into());
                return;
            }
        };
        let plan_ids: Vec<i64> = plan.iter().map(|t| t.id).collect();
        let detail = plan
            .iter()
            .map(|t| format!("#{}  {} -> {}", t.id, t.src_path, t.dst_path))
            .collect::<Vec<_>>()
            .join("\n");

        let db_run = db_p.clone();
        if plan.len() > 1 {
            let msg = format!(
                "Transaction #{tx_id} has {} co-dependent file operations with overlapping paths. Undo all {} items together?",
                plan.len(),
                plan.len()
            );
            confirm_tx.confirm_always(
                &ui,
                "Undo Co-dependent Operations",
                &msg,
                &detail,
                "Undo All",
                move |ui| spawn_undo_tx_plan(ui, &db_run, plan_ids),
            );
        } else {
            confirm_tx.confirm_or_run(
                &ui,
                "Undo File Operation",
                "Restore this moved folder back to its original location?",
                &detail,
                "Undo",
                move |ui| spawn_undo_tx_plan(ui, &db_run, plan_ids),
            );
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path;
    ui.on_history_undo_ui_requested(move |entry_id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_history_status_message("Failed to open database.".into());
            return;
        };
        let plan = match find_codependent_ui_history(&db, entry_id as i64) {
            Ok(p) => p,
            Err(err) => {
                ui.set_history_status_message(format!("Cannot undo #{entry_id}: {err}").into());
                return;
            }
        };
        let plan_ids: Vec<i64> = plan.iter().map(|e| e.id).collect();
        let detail = plan
            .iter()
            .map(|e| format!("#{} [{}] {}", e.id, ui_action_label(e.action_kind), e.summary))
            .collect::<Vec<_>>()
            .join("\n");

        let db_run = db_p.clone();
        let watcher_run = Arc::clone(&active_watcher);
        let sup_run = suppression.clone();
        let run_undo = move |ui: &AppWindow| {
            let Ok(db) = Db::open(&db_run) else {
                ui.set_history_status_message("Failed to open database.".into());
                return;
            };
            match undo_ui_history_plan(&db, &plan_ids) {
                Ok(n) => {
                    crate::logger::info(&format!(
                        "Undo UI history succeeded: reverted {n} item(s) ({plan_ids:?})"
                    ));
                    refresh_history(ui, &db);
                    refresh_watchers(ui, &db);
                    refresh_symlinks_roots(ui, &db);
                    refresh_custom_links(ui, &db);
                    refresh_disks_summary(ui, &db);
                    let _ = sync_watcher(&db_run, &watcher_run, &sup_run, ui.as_weak());
                    ui.set_history_status_message(
                        format!("Reverted {n} UI/config change(s).").into(),
                    );
                }
                Err(err) => {
                    crate::logger::error(&format!(
                        "Undo UI history failed ({plan_ids:?}): {err}"
                    ));
                    ui.set_history_status_message(format!("Undo failed: {err}").into());
                }
            }
        };

        if plan.len() > 1 {
            let msg = format!(
                "This change has {} co-dependent configuration entries. Undo all {} items together?",
                plan.len(),
                plan.len()
            );
            confirm.confirm_always(
                &ui,
                "Undo Co-dependent Changes",
                &msg,
                &detail,
                "Undo All",
                run_undo,
            );
        } else {
            confirm.confirm_or_run(
                &ui,
                "Undo Configuration Change",
                "Revert this UI/configuration change?",
                &detail,
                "Undo",
                run_undo,
            );
        }
    });
}

fn spawn_undo_tx_plan(ui: &AppWindow, db_path: &Path, plan_ids: Vec<i64>) {
    ui.set_history_is_busy(true);
    ui.set_history_status_message(format!("Undoing {} transaction(s)...", plan_ids.len()).into());
    crate::logger::info(&format!("Undo tx plan started: {plan_ids:?}"));

    let ui_done = ui.as_weak();
    let db_thread = db_path.to_path_buf();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<Vec<i64>, String> {
            let db = Db::open(&db_thread).map_err(|e| e.to_string())?;
            undo_tx_plan(&db, &plan_ids).map_err(|e| e.to_string())
        })();

        match &outcome {
            Ok(undone) => crate::logger::info(&format!(
                "Undo tx plan succeeded: rolled back {undone:?}"
            )),
            Err(err) => crate::logger::error(&format!(
                "Undo tx plan failed ({plan_ids:?}): {err}"
            )),
        }

        let _ = ui_done.upgrade_in_event_loop(move |ui| {
            ui.set_history_is_busy(false);
            match outcome {
                Ok(undone) => {
                    ui.set_history_status_message(
                        format!("Successfully rolled back {} transaction(s).", undone.len()).into(),
                    );
                }
                Err(err) => {
                    crate::logger::error(&format!(
                        "Undo UI history failed ({plan_ids:?}): {err}"
                    ));
                    ui.set_history_status_message(format!("Undo failed: {err}").into());
                }
            }
            if let Ok(db) = Db::open(&db_thread) {
                refresh_history(&ui, &db);
                refresh_symlinks_roots(&ui, &db);
                refresh_custom_links(&ui, &db);
                refresh_disks_summary(&ui, &db);
            }
        });
    });
}

fn ui_action_label(kind: i64) -> &'static str {
    match kind {
        ui_action_kind::ADD_WATCH_ROOT => "Add Watch Root",
        ui_action_kind::REMOVE_WATCH_ROOT => "Remove Watch Root",
        ui_action_kind::ADD_SORT_RULE => "Add Sort Rule",
        ui_action_kind::REMOVE_SORT_RULE => "Remove Sort Rule",
        ui_action_kind::ADD_WHITELIST => "Add Whitelist",
        ui_action_kind::REMOVE_WHITELIST => "Remove Whitelist",
        ui_action_kind::ADD_CUSTOM_LINK => "Add Custom Link",
        ui_action_kind::REMOVE_CUSTOM_LINK => "Remove Custom Link",
        _ => "Config Change",
    }
}

fn format_unix_utc(ts: i64) -> String {
    if ts <= 0 {
        return "—".to_string();
    }
    let days = ts.div_euclid(86_400);
    let secs = ts.rem_euclid(86_400);
    let hour = secs / 3_600;
    let min = (secs % 3_600) / 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02} UTC")
}

/// Howard Hinnant's civil-from-days algorithm (epoch 1970-01-01).
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}
