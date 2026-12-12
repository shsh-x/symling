use super::confirm::ConfirmState;
use super::disks::refresh_disks_summary;
use super::symlinks::refresh_symlinks_roots;
use super::history::refresh_history;
use super::picker::pick_folder_native;
use crate::db::{action_kind, match_kind, ui_action_kind, watch_mode, Db, SortRule};
use crate::engine;
use crate::engine::history::encode_meta;
use crate::watcher::{DebouncedWatcher, SuppressionSet};
use crate::{AppWindow, SortRuleItem, WatchRootItem};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

pub(crate) fn bind_watcher_callbacks(
    ui: &AppWindow,
    db_path: PathBuf,
    active_watcher: Arc<Mutex<Option<DebouncedWatcher>>>,
    suppression: SuppressionSet,
    confirm: ConfirmState,
) {
    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    let watcher_ref = Arc::clone(&active_watcher);
    let sup_ref = suppression.clone();
    ui.on_add_watch_root_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(picked) = pick_folder_native("Select a folder to watch") else {
            return;
        };
        let mode = if ui.get_settings_advanced_mode()
            && ui.get_settings_default_watcher_mode_index() == 1
        {
            watch_mode::ACTIVE_WATCHER
        } else {
            watch_mode::MANUAL
        };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_watchers_status_message("Failed to open database.".into());
            return;
        };
        if let Err(err) = db.add_watch_root(&picked, mode) {
            ui.set_watchers_status_message(format!("Failed to add watched folder: {err}").into());
            return;
        }
        let meta = encode_meta(&[("mode", &mode.to_string()), ("enabled", "1")]);
        let _ = db.record_ui_history(
            ui_action_kind::ADD_WATCH_ROOT,
            &format!("Added watched folder: {picked}"),
            &picked,
            &meta,
        );
        refresh_watchers(&ui, &db);
        refresh_history(&ui, &db);
        refresh_disks_summary(&ui, &db);
        if let Err(err) = sync_watcher(&db_p, &watcher_ref, &sup_ref, ui.as_weak()) {
            ui.set_watchers_status_message(format!("Folder added, watcher warning: {err}").into());
        } else {
            ui.set_watchers_status_message(format!("Added watched folder: {picked}").into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    let watcher_ref = Arc::clone(&active_watcher);
    let sup_ref = suppression.clone();
    ui.on_toggle_watch_root_enabled_requested(move |id, enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_watchers_status_message("Failed to open database.".into());
            return;
        };
        if let Err(err) = db.set_watch_root_enabled(id as i64, enabled) {
            ui.set_watchers_status_message(format!("Failed to update folder: {err}").into());
            return;
        }
        refresh_watchers(&ui, &db);
        if let Err(err) = sync_watcher(&db_p, &watcher_ref, &sup_ref, ui.as_weak()) {
            ui.set_watchers_status_message(format!("Updated folder, watcher warning: {err}").into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    let watcher_ref = Arc::clone(&active_watcher);
    let sup_ref = suppression.clone();
    ui.on_toggle_watch_root_mode_requested(move |id, is_active| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_watchers_status_message("Failed to open database.".into());
            return;
        };
        let roots = db.list_watch_roots().unwrap_or_default();
        let Some(wr) = roots.into_iter().find(|r| r.id == id as i64) else {
            ui.set_watchers_status_message("Watched folder not found.".into());
            return;
        };
        let mode = if is_active {
            watch_mode::ACTIVE_WATCHER
        } else {
            watch_mode::MANUAL
        };
        if let Err(err) = db.add_watch_root(&wr.path, mode) {
            ui.set_watchers_status_message(format!("Failed to update mode: {err}").into());
            return;
        }
        refresh_watchers(&ui, &db);
        if let Err(err) = sync_watcher(&db_p, &watcher_ref, &sup_ref, ui.as_weak()) {
            ui.set_watchers_status_message(format!("Mode updated, watcher warning: {err}").into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    let watcher_ref = Arc::clone(&active_watcher);
    let sup_ref = suppression.clone();
    let confirm_rm_root = confirm.clone();
    ui.on_remove_watch_root_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let detail = Db::open(&db_p)
            .ok()
            .and_then(|db| {
                db.list_watch_roots()
                    .ok()
                    .and_then(|roots| roots.into_iter().find(|r| r.id == id as i64))
                    .map(|r| r.path)
            })
            .unwrap_or_else(|| format!("Watch root #{id}"));
        let db_run = db_p.clone();
        let watcher_run = Arc::clone(&watcher_ref);
        let sup_run = sup_ref.clone();
        confirm_rm_root.confirm_or_run(
            &ui,
            "Remove Watched Folder",
            "Remove this watched folder from Watchers? Global rules will remain intact.",
            &detail,
            "Remove",
            move |ui| {
                let Ok(db) = Db::open(&db_run) else {
                    ui.set_watchers_status_message("Failed to open database.".into());
                    return;
                };
                let prev_root = db
                    .list_watch_roots()
                    .ok()
                    .and_then(|roots| roots.into_iter().find(|r| r.id == id as i64));
                if let Err(err) = db.remove_watch_root(id as i64) {
                    ui.set_watchers_status_message(
                        format!("Failed to remove watched folder: {err}").into(),
                    );
                    return;
                }
                if let Some(wr) = prev_root {
                    let meta = encode_meta(&[
                        ("mode", &wr.mode.to_string()),
                        ("enabled", if wr.enabled { "1" } else { "0" }),
                    ]);
                    let _ = db.record_ui_history(
                        ui_action_kind::REMOVE_WATCH_ROOT,
                        &format!("Removed watched folder: {}", wr.path),
                        &wr.path,
                        &meta,
                    );
                }
                if ui.get_sort_rules_dialog_open() && ui.get_sort_rules_dialog_root_id() == id {
                    ui.set_sort_rules_dialog_open(false);
                }
                refresh_watchers(ui, &db);
                refresh_history(ui, &db);
                refresh_disks_summary(ui, &db);
                if let Err(err) = sync_watcher(&db_run, &watcher_run, &sup_run, ui.as_weak()) {
                    ui.set_watchers_status_message(
                        format!("Removed folder, watcher warning: {err}").into(),
                    );
                } else {
                    ui.set_watchers_status_message("Removed watched folder.".into());
                }
            },
        );
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_open_sort_rules_requested(move |root_id, root_path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_sort_rules_dialog_root_id(root_id);
        ui.set_sort_rules_dialog_root_path(root_path);
        ui.set_sort_rules_dialog_error("".into());
        if let Ok(db) = Db::open(&db_p) {
            refresh_sort_rules_dialog(&ui, &db);
        }
        ui.set_sort_rules_dialog_open(true);
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_move_sort_rule_up_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_sort_rules_dialog_error("Failed to open database.".into());
            return;
        };
        let root_id = ui.get_sort_rules_dialog_root_id() as i64;
        if let Err(err) = db.reorder_root_sort_rule(root_id, id as i64, true) {
            ui.set_sort_rules_dialog_error(format!("Failed to reorder rule: {err}").into());
            return;
        }
        refresh_sort_rules_dialog(&ui, &db);
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_move_sort_rule_down_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_sort_rules_dialog_error("Failed to open database.".into());
            return;
        };
        let root_id = ui.get_sort_rules_dialog_root_id() as i64;
        if let Err(err) = db.reorder_root_sort_rule(root_id, id as i64, false) {
            ui.set_sort_rules_dialog_error(format!("Failed to reorder rule: {err}").into());
            return;
        }
        refresh_sort_rules_dialog(&ui, &db);
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_toggle_sort_rule_enabled_requested(move |id, enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_sort_rules_dialog_error("Failed to open database.".into());
            return;
        };
        let root_id = ui.get_sort_rules_dialog_root_id() as i64;
        if let Err(err) = db.set_root_rule_enabled(root_id, id as i64, enabled) {
            ui.set_sort_rules_dialog_error(format!("Failed to update rule: {err}").into());
            return;
        }
        refresh_watchers(&ui, &db);
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_open_global_rules_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_global_rules_dialog_builder_open(false);
        ui.set_global_rules_dialog_editing_id(0);
        ui.set_global_rules_dialog_new_name("".into());
        ui.set_global_rules_dialog_new_pattern("".into());
        ui.set_global_rules_dialog_error("".into());
        if let Ok(db) = Db::open(&db_p) {
            refresh_global_rules_dialog(&ui, &db);
        }
        ui.set_global_rules_dialog_open(true);
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_save_global_rule_requested(
        move |rule_id, name, match_idx, pattern, target_dir, action_idx| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let name_str = name.trim().to_string();
            let pattern_str = pattern.trim().to_string();
            let target_str = target_dir.trim().to_string();
            if name_str.is_empty() || pattern_str.is_empty() || target_str.is_empty() {
                ui.set_global_rules_dialog_error(
                    "Enter rule name, pattern, and target directory.".into(),
                );
                return;
            }
            let match_k = match match_idx {
                1 => match_kind::FILE_EXT,
                2 => match_kind::SIZE_GT_MB,
                _ => match_kind::FOLDER_NAME_GLOB,
            };
            if match_k == match_kind::SIZE_GT_MB {
                if let Err(err) = engine::rules::parse_size_pattern(&pattern_str) {
                    ui.set_global_rules_dialog_error(err.into());
                    return;
                }
            }
            let action_k = match action_idx {
                1 => action_kind::MOVE_ONLY,
                _ => action_kind::MOVE_AND_LINK,
            };

            let Ok(db) = Db::open(&db_p) else {
                ui.set_global_rules_dialog_error("Failed to open database.".into());
                return;
            };

            if rule_id > 0 {
                match db.update_global_sort_rule(
                    rule_id as i64,
                    &name_str,
                    match_k,
                    &pattern_str,
                    &target_str,
                    action_k,
                ) {
                    Ok(true) => {
                        ui.set_global_rules_dialog_builder_open(false);
                        ui.set_global_rules_dialog_editing_id(0);
                        ui.set_global_rules_dialog_new_name("".into());
                        ui.set_global_rules_dialog_new_pattern("".into());
                        ui.set_global_rules_dialog_error("".into());
                        refresh_watchers(&ui, &db);
                        ui.set_watchers_status_message(
                            format!("Updated global rule: {name_str}").into(),
                        );
                    }
                    Ok(false) => {
                        ui.set_global_rules_dialog_error("Rule no longer exists.".into());
                    }
                    Err(err) => {
                        ui.set_global_rules_dialog_error(
                            format!("Failed to update rule: {err}").into(),
                        );
                    }
                }
                return;
            }

            let new_id = match db.add_global_sort_rule(
                &name_str,
                match_k,
                &pattern_str,
                &target_str,
                action_k,
            ) {
                Ok(id) => id,
                Err(err) => {
                    ui.set_global_rules_dialog_error(format!("Failed to add rule: {err}").into());
                    return;
                }
            };
            let meta = encode_meta(&[
                ("rule_id", &new_id.to_string()),
                ("name", &name_str),
            ]);
            let _ = db.record_ui_history(
                ui_action_kind::ADD_SORT_RULE,
                &format!("Added global sort rule: {name_str} ({pattern_str} -> {target_str})"),
                &target_str,
                &meta,
            );
            ui.set_global_rules_dialog_builder_open(false);
            ui.set_global_rules_dialog_new_name("".into());
            ui.set_global_rules_dialog_new_pattern("".into());
            ui.set_global_rules_dialog_error("".into());
            refresh_watchers(&ui, &db);
            refresh_history(&ui, &db);
            ui.set_watchers_status_message(format!("Added global rule: {name_str}").into());
        },
    );

    let ui_weak = ui.as_weak();
    let db_p = db_path;
    let confirm_rm_rule = confirm;
    ui.on_remove_global_rule_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let detail = Db::open(&db_p)
            .ok()
            .and_then(|db| db.get_sort_rule(id as i64).ok().flatten())
            .map(|r| format!("{} ({} -> {})", r.name, r.pattern, r.target_dir))
            .unwrap_or_else(|| format!("Auto-sort rule #{id}"));
        let db_run = db_p.clone();
        confirm_rm_rule.confirm_or_run(
            &ui,
            "Delete Global Rule",
            "Delete this global auto-sort rule from all watched folders?",
            &detail,
            "Delete",
            move |ui| {
                let Ok(db) = Db::open(&db_run) else {
                    ui.set_global_rules_dialog_error("Failed to open database.".into());
                    return;
                };
                let prev_rule = db.get_sort_rule(id as i64).ok().flatten();
                if let Err(err) = db.remove_sort_rule(id as i64) {
                    ui.set_global_rules_dialog_error(format!("Failed to delete rule: {err}").into());
                    return;
                }
                if let Some(r) = prev_rule {
                    let meta = encode_meta(&[
                        ("name", &r.name),
                        ("match_kind", &r.match_kind.to_string()),
                        ("pattern", &r.pattern),
                        ("target_dir", &r.target_dir),
                        ("action_kind", &r.action_kind.to_string()),
                    ]);
                    let _ = db.record_ui_history(
                        ui_action_kind::REMOVE_SORT_RULE,
                        &format!(
                            "Deleted global sort rule: {} ({} -> {})",
                            r.name, r.pattern, r.target_dir
                        ),
                        "",
                        &meta,
                    );
                }
                if ui.get_global_rules_dialog_editing_id() == id {
                    ui.set_global_rules_dialog_editing_id(0);
                    ui.set_global_rules_dialog_new_name("".into());
                    ui.set_global_rules_dialog_new_pattern("".into());
                }
                refresh_watchers(ui, &db);
                refresh_history(ui, &db);
                ui.set_watchers_status_message("Deleted global auto-sort rule.".into());
            },
        );
    });

    let ui_weak = ui.as_weak();
    ui.on_global_rules_browse_target_dir_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if let Some(picked) = pick_folder_native("Select target directory for rule") {
            ui.set_global_rules_dialog_new_target_dir(picked.into());
        }
    });
}

pub(crate) fn refresh_watchers(ui: &AppWindow, db: &Db) {
    refresh_symlinks_roots(ui, db);
    let roots = db.list_watch_roots().unwrap_or_default();
    let root_rules = db.list_all_root_sort_rules().unwrap_or_default();

    let mut rule_counts: HashMap<i64, i32> = HashMap::new();
    for r in &root_rules {
        if r.enabled {
            *rule_counts.entry(r.root_id).or_insert(0) += 1;
        }
    }

    let root_items: Vec<WatchRootItem> = roots
        .into_iter()
        .map(|wr| {
            let is_active = wr.mode == watch_mode::ACTIVE_WATCHER;
            WatchRootItem {
                id: wr.id as i32,
                path: wr.path.into(),
                enabled: wr.enabled,
                is_active,
                rule_count: *rule_counts.get(&wr.id).unwrap_or(&0),
            }
        })
        .collect();

    ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(root_items))));
    if ui.get_sort_rules_dialog_open() {
        refresh_sort_rules_dialog(ui, db);
    }
    if ui.get_global_rules_dialog_open() {
        refresh_global_rules_dialog(ui, db);
    }
}

fn sort_rule_to_item(rule: &SortRule, enabled: bool, assigned: bool, priority: i64) -> SortRuleItem {
    let match_kind_text = match rule.match_kind {
        match_kind::FILE_EXT => "File Extension",
        match_kind::SIZE_GT_MB => "Size",
        _ => "Folder Glob",
    };
    let action_kind_text = match rule.action_kind {
        action_kind::MOVE_ONLY => "Move only",
        _ => "Move & Link",
    };
    SortRuleItem {
        id: rule.id as i32,
        name: rule.name.clone().into(),
        match_kind: rule.match_kind as i32,
        match_kind_text: match_kind_text.into(),
        pattern: rule.pattern.clone().into(),
        target_dir: rule.target_dir.clone().into(),
        action_kind: rule.action_kind as i32,
        action_kind_text: action_kind_text.into(),
        enabled,
        assigned,
        priority: priority as i32,
    }
}

pub(crate) fn refresh_sort_rules_dialog(ui: &AppWindow, db: &Db) {
    let root_id = ui.get_sort_rules_dialog_root_id() as i64;
    let assigned_rules = db.list_sort_rules_for_root(root_id).unwrap_or_default();
    let all_global = db.list_all_sort_rules().unwrap_or_default();

    let assigned_ids: HashSet<i64> = assigned_rules.iter().map(|r| r.rule.id).collect();
    let mut items: Vec<SortRuleItem> = assigned_rules
        .iter()
        .map(|r| sort_rule_to_item(&r.rule, r.enabled, true, r.priority))
        .collect();

    for rule in all_global {
        if !assigned_ids.contains(&rule.id) {
            items.push(sort_rule_to_item(&rule, false, false, 0));
        }
    }

    ui.set_sort_rules_dialog_rules(ModelRc::from(Rc::new(VecModel::from(items))));
}

pub(crate) fn refresh_global_rules_dialog(ui: &AppWindow, db: &Db) {
    let all_global = db.list_all_sort_rules().unwrap_or_default();
    let items: Vec<SortRuleItem> = all_global
        .iter()
        .map(|r| sort_rule_to_item(r, true, false, 0))
        .collect();
    ui.set_global_rules_dialog_rules(ModelRc::from(Rc::new(VecModel::from(items))));
}

pub(crate) fn sync_watcher(
    db_path: &Path,
    watcher_slot: &Arc<Mutex<Option<DebouncedWatcher>>>,
    suppression: &SuppressionSet,
    ui_weak: slint::Weak<AppWindow>,
) -> Result<(), String> {
    let mut guard = watcher_slot
        .lock()
        .map_err(|_| "watcher lock poisoned".to_string())?;
    *guard = None;

    let db = Db::open(db_path).map_err(|e| e.to_string())?;
    let active_paths: Vec<PathBuf> = db
        .list_watch_roots()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|wr| wr.enabled && wr.mode == watch_mode::ACTIVE_WATCHER)
        .map(|wr| PathBuf::from(wr.path))
        .filter(|p| p.is_dir())
        .collect();

    if active_paths.is_empty() {
        return Ok(());
    }

    let active_count = active_paths.len();
    let (watcher, rx) = match DebouncedWatcher::new(active_paths, suppression.clone()) {
        Ok(pair) => pair,
        Err(err) => {
            let msg = err.to_string();
            crate::logger::error(&format!("Watcher start failed: {msg}"));
            return Err(msg);
        }
    };
    *guard = Some(watcher);
    crate::logger::info(&format!("Watcher active on {active_count} root(s)"));

    let db_thread = db_path.to_path_buf();
    let sup_thread = suppression.clone();
    std::thread::spawn(move || {
        while let Ok(entry_path) = rx.recv() {
            if let Some(msg) = process_watched_entry(&db_thread, &entry_path, &sup_thread) {
                let db_ui = db_thread.clone();
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    ui.set_watchers_status_message(msg.into());
                    if let Ok(db) = Db::open(&db_ui) {
                        refresh_symlinks_roots(&ui, &db);
                    }
                });
            }
        }
    });

    Ok(())
}

pub(crate) fn process_watched_entry(
    db_path: &Path,
    entry_path: &Path,
    suppression: &SuppressionSet,
) -> Option<String> {
    if !entry_path.exists() {
        return None;
    }
    let db = Db::open(db_path).ok()?;
    let roots = db.list_watch_roots().ok()?;
    let matching_root = roots
        .into_iter()
        .filter(|wr| wr.enabled && wr.mode == watch_mode::ACTIVE_WATCHER)
        .find(|wr| entry_path.starts_with(Path::new(&wr.path)))?;

    let size_bytes = entry_size_bytes(entry_path);
    let rule = match engine::rules::match_rule(&db, matching_root.id, entry_path, size_bytes) {
        Ok(Some(r)) => r,
        Ok(None) => return None,
        Err(err) => {
            crate::logger::error(&format!(
                "Watcher rule check failed for {}: {err}",
                entry_path.display()
            ));
            return Some(format!("Watcher rule check failed: {err}"));
        }
    };

    suppression.suppress(entry_path);
    if let Some(name) = entry_path.file_name() {
        suppression.suppress(Path::new(&rule.target_dir).join(name));
    }

    match engine::rules::apply_rule(&db, entry_path, &rule) {
        Ok(tx_id) => {
            crate::logger::info(&format!(
                "Watcher auto-sorted {} via \"{}\" (tx #{tx_id})",
                entry_path.display(),
                rule.name
            ));
            Some(format!(
                "Auto-sorted {} via \"{}\" (tx #{tx_id}).",
                entry_path.display(),
                rule.name
            ))
        }
        Err(err) => {
            crate::logger::error(&format!(
                "Watcher auto-sort failed for {} ({}): {err}",
                entry_path.display(),
                rule.name
            ));
            Some(format!(
                "Auto-sort failed for {} ({}): {err}",
                entry_path.display(),
                rule.name
            ))
        }
    }
}

pub(crate) fn entry_size_bytes(path: &Path) -> u64 {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    };

    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    let attrs = meta.file_attributes();
    if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return 0;
    }
    if (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0 {
        return meta.len();
    }

    let mut total: u64 = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            let a = m.file_attributes();
            if (a & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                continue;
            }
            if (a & FILE_ATTRIBUTE_DIRECTORY) != 0 {
                stack.push(p);
            } else {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}
