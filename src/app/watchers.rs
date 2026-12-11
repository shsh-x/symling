use super::confirm::ConfirmState;
use super::core::{refresh_disks_summary, refresh_symlinks_roots};
use super::history::refresh_history;
use super::picker::pick_folder_native;
use crate::db::{action_kind, match_kind, ui_action_kind, watch_mode, Db};
use crate::engine;
use crate::engine::history::encode_meta;
use crate::watcher::{DebouncedWatcher, SuppressionSet};
use crate::{AppWindow, SortRuleItem, WatchRootItem};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::collections::HashMap;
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
        let mode = if ui.get_settings_advanced_mode() {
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
            "Remove this watched folder and all auto-sort rules attached to it?",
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
                    ui.set_watchers_status_message(
                        "Removed watched folder and its associated rules.".into(),
                    );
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
    ui.on_add_sort_rule_requested(
        move |root_id, name, match_idx, pattern, target_dir, action_idx| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let name_str = name.trim().to_string();
            let pattern_str = pattern.trim().to_string();
            let target_str = target_dir.trim().to_string();
            if name_str.is_empty() || pattern_str.is_empty() || target_str.is_empty() {
                ui.set_sort_rules_dialog_error(
                    "Enter rule name, pattern, and target directory.".into(),
                );
                return;
            }
            let match_k = match match_idx {
                1 => match_kind::FILE_EXT,
                2 => match_kind::SIZE_GT_MB,
                _ => match_kind::FOLDER_NAME_GLOB,
            };
            let action_k = match action_idx {
                1 => action_kind::MOVE_ONLY,
                _ => action_kind::MOVE_AND_LINK,
            };

            let Ok(db) = Db::open(&db_p) else {
                ui.set_sort_rules_dialog_error("Failed to open database.".into());
                return;
            };
            let priority = db.next_sort_rule_priority(root_id as i64).unwrap_or(10);
            let rule_id = match db.add_sort_rule(
                &name_str,
                root_id as i64,
                priority,
                match_k,
                &pattern_str,
                &target_str,
                action_k,
            ) {
                Ok(id) => id,
                Err(err) => {
                    ui.set_sort_rules_dialog_error(format!("Failed to add rule: {err}").into());
                    return;
                }
            };
            let root_path = db
                .list_watch_roots()
                .ok()
                .and_then(|roots| roots.into_iter().find(|r| r.id == root_id as i64))
                .map(|r| r.path)
                .unwrap_or_default();
            let meta = encode_meta(&[
                ("rule_id", &rule_id.to_string()),
                ("name", &name_str),
            ]);
            let _ = db.record_ui_history(
                ui_action_kind::ADD_SORT_RULE,
                &format!("Added sort rule: {name_str} ({pattern_str} -> {target_str})"),
                &root_path,
                &meta,
            );
            ui.set_sort_rules_dialog_new_name("".into());
            ui.set_sort_rules_dialog_new_pattern("".into());
            ui.set_sort_rules_dialog_error("".into());
            refresh_watchers(&ui, &db);
            refresh_history(&ui, &db);
            ui.set_watchers_status_message(format!("Added auto-sort rule: {name_str}").into());
        },
    );

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_move_sort_rule_up_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_sort_rules_dialog_error("Failed to open database.".into());
            return;
        };
        if let Err(err) = db.reorder_sort_rule(id as i64, true) {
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
        if let Err(err) = db.reorder_sort_rule(id as i64, false) {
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
        if let Err(err) = db.set_sort_rule_enabled(id as i64, enabled) {
            ui.set_sort_rules_dialog_error(format!("Failed to update rule: {err}").into());
            return;
        }
        refresh_sort_rules_dialog(&ui, &db);
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    let confirm_rm_rule = confirm;
    ui.on_remove_sort_rule_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let detail = Db::open(&db_p)
            .ok()
            .and_then(|db| {
                db.list_all_sort_rules()
                    .ok()
                    .and_then(|rules| rules.into_iter().find(|r| r.id == id as i64))
                    .map(|r| format!("{} ({} -> {})", r.name, r.pattern, r.target_dir))
            })
            .unwrap_or_else(|| format!("Auto-sort rule #{id}"));
        let db_run = db_p.clone();
        confirm_rm_rule.confirm_or_run(
            &ui,
            "Remove Auto-Sort Rule",
            "Remove this auto-sort rule?",
            &detail,
            "Remove",
            move |ui| {
                let Ok(db) = Db::open(&db_run) else {
                    ui.set_sort_rules_dialog_error("Failed to open database.".into());
                    return;
                };
                let prev_rule = db
                    .list_all_sort_rules()
                    .ok()
                    .and_then(|rules| rules.into_iter().find(|r| r.id == id as i64));
                let root_path = prev_rule
                    .as_ref()
                    .and_then(|r| {
                        db.list_watch_roots()
                            .ok()
                            .and_then(|roots| roots.into_iter().find(|w| w.id == r.root_id))
                            .map(|w| w.path)
                    })
                    .unwrap_or_default();
                if let Err(err) = db.remove_sort_rule(id as i64) {
                    ui.set_sort_rules_dialog_error(format!("Failed to remove rule: {err}").into());
                    return;
                }
                if let Some(r) = prev_rule {
                    let meta = encode_meta(&[
                        ("name", &r.name),
                        ("priority", &r.priority.to_string()),
                        ("match_kind", &r.match_kind.to_string()),
                        ("pattern", &r.pattern),
                        ("target_dir", &r.target_dir),
                        ("action_kind", &r.action_kind.to_string()),
                        ("enabled", if r.enabled { "1" } else { "0" }),
                    ]);
                    let _ = db.record_ui_history(
                        ui_action_kind::REMOVE_SORT_RULE,
                        &format!("Removed sort rule: {} ({} -> {})", r.name, r.pattern, r.target_dir),
                        &root_path,
                        &meta,
                    );
                }
                refresh_watchers(ui, &db);
                refresh_history(ui, &db);
                ui.set_watchers_status_message("Removed auto-sort rule.".into());
            },
        );
    });

    let ui_weak = ui.as_weak();
    ui.on_sort_rules_browse_target_dir_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if let Some(picked) = pick_folder_native("Select target directory for rule") {
            ui.set_sort_rules_dialog_new_target_dir(picked.into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path;
    let sup_ref = suppression;
    ui.on_run_rules_now_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_watchers_is_busy(true);
        ui.set_watchers_status_message("Scanning watched folders and applying rules...".into());

        let ui_done = ui.as_weak();
        let db_thread = db_p.clone();
        let sup_thread = sup_ref.clone();
        std::thread::spawn(move || {
            let result = run_all_rules_now(&db_thread, &sup_thread);
            let _ = ui_done.upgrade_in_event_loop(move |ui| {
                ui.set_watchers_is_busy(false);
                match result {
                    Ok((applied, errors)) => {
                        if errors == 0 {
                            ui.set_watchers_status_message(
                                format!("Scan finished: {applied} item(s) sorted.").into(),
                            );
                        } else {
                            ui.set_watchers_status_message(
                                format!("Scan finished: {applied} sorted, {errors} failed.").into(),
                            );
                        }
                    }
                    Err(err) => {
                        ui.set_watchers_status_message(format!("Scan failed: {err}").into());
                    }
                }
                if let Ok(db) = Db::open(&db_thread) {
                    refresh_symlinks_roots(&ui, &db);
                }
            });
        });
    });
}

pub(crate) fn refresh_watchers(ui: &AppWindow, db: &Db) {
    refresh_symlinks_roots(ui, db);
    let roots = db.list_watch_roots().unwrap_or_default();
    let rules = db.list_all_sort_rules().unwrap_or_default();

    let mut rule_counts: HashMap<i64, i32> = HashMap::new();
    for r in &rules {
        *rule_counts.entry(r.root_id).or_insert(0) += 1;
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
}

pub(crate) fn refresh_sort_rules_dialog(ui: &AppWindow, db: &Db) {
    let root_id = ui.get_sort_rules_dialog_root_id() as i64;
    let root_path = ui.get_sort_rules_dialog_root_path();
    let rules = db.list_sort_rules_for_root(root_id).unwrap_or_default();
    let items: Vec<SortRuleItem> = rules
        .into_iter()
        .map(|r| {
            let match_kind_text = match r.match_kind {
                match_kind::FILE_EXT => "File Extension",
                match_kind::SIZE_GT_MB => "Size > MB",
                _ => "Folder Glob",
            };
            let action_kind_text = match r.action_kind {
                action_kind::MOVE_ONLY => "Move only",
                _ => "Move & Link",
            };
            SortRuleItem {
                id: r.id as i32,
                name: r.name.into(),
                root_id: r.root_id as i32,
                root_path: root_path.clone(),
                priority: r.priority as i32,
                match_kind_text: match_kind_text.into(),
                pattern: r.pattern.into(),
                target_dir: r.target_dir.into(),
                action_kind_text: action_kind_text.into(),
                enabled: r.enabled,
            }
        })
        .collect();
    ui.set_sort_rules_dialog_rules(ModelRc::from(Rc::new(VecModel::from(items))));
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

    let (watcher, rx) =
        DebouncedWatcher::new(active_paths, suppression.clone()).map_err(|e| e.to_string())?;
    *guard = Some(watcher);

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
        Err(err) => return Some(format!("Watcher rule check failed: {err}")),
    };

    suppression.suppress(entry_path);
    if let Some(name) = entry_path.file_name() {
        suppression.suppress(Path::new(&rule.target_dir).join(name));
    }

    match engine::rules::apply_rule(&db, entry_path, &rule) {
        Ok(tx_id) => Some(format!(
            "Auto-sorted {} via \"{}\" (tx #{tx_id}).",
            entry_path.display(),
            rule.name
        )),
        Err(err) => Some(format!(
            "Auto-sort failed for {} ({}): {err}",
            entry_path.display(),
            rule.name
        )),
    }
}

pub(crate) fn run_all_rules_now(
    db_path: &Path,
    suppression: &SuppressionSet,
) -> Result<(usize, usize), String> {
    let db = Db::open(db_path).map_err(|e| e.to_string())?;
    let roots = db.list_watch_roots().map_err(|e| e.to_string())?;
    let mut applied = 0usize;
    let mut errors = 0usize;

    for wr in roots.into_iter().filter(|r| r.enabled) {
        let root_path = Path::new(&wr.path);
        if !root_path.is_dir() {
            continue;
        }
        let Ok(read_dir) = std::fs::read_dir(root_path) else {
            errors += 1;
            continue;
        };
        for entry_res in read_dir {
            let Ok(entry) = entry_res else { continue };
            let entry_path = entry.path();
            if entry_path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".__symling_bak"))
            {
                continue;
            }
            let size_bytes = entry_size_bytes(&entry_path);
            match engine::rules::match_rule(&db, wr.id, &entry_path, size_bytes) {
                Ok(Some(rule)) => {
                    suppression.suppress(&entry_path);
                    if let Some(name) = entry_path.file_name() {
                        suppression.suppress(Path::new(&rule.target_dir).join(name));
                    }
                    match engine::rules::apply_rule(&db, &entry_path, &rule) {
                        Ok(_) => applied += 1,
                        Err(_) => errors += 1,
                    }
                }
                Ok(None) => {}
                Err(_) => errors += 1,
            }
        }
    }

    Ok((applied, errors))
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
