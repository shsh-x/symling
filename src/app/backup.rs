use super::disks::refresh_disks_summary;
use super::settings::refresh_settings_from_db;
use super::symlinks::{refresh_custom_links, refresh_symlinks_roots};
use super::history::refresh_history;
use super::picker::{pick_backup_open_native, pick_backup_save_native, pick_folder_native};
use super::watchers::{refresh_watchers, sync_watcher};
use crate::db::backup::{
    extract_drive_letter, remap_drive_prefix, validate_backup_against_drives, BackupData,
    BackupPathEntry, BackupSelection,
};
use crate::db::Db;
use crate::watcher::{DebouncedWatcher, SuppressionSet};
use crate::{AppWindow, RestoreDriveGroup, RestorePathItem};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

struct PendingRestore {
    backup: BackupData,
    available_drives: Vec<String>,
    entries: Vec<BackupPathEntry>,
    drive_targets: HashMap<String, String>,
    item_paths: HashMap<usize, String>,
}

fn current_available_drives() -> Vec<String> {
    let mut drives: Vec<String> = crate::disks::list_disks()
        .into_iter()
        .filter_map(|d| extract_drive_letter(&d.letter))
        .collect();
    if drives.is_empty() {
        for ch in b'A'..=b'Z' {
            let root = format!("{}:\\", ch as char);
            if std::path::Path::new(&root).exists() {
                drives.push(format!("{}:", ch as char));
            }
        }
    }
    drives.sort();
    drives.dedup();
    drives
}

fn sync_restore_dialog_ui(ui: &AppWindow, state: &PendingRestore) {
    let avail_set: HashSet<String> = state.available_drives.iter().cloned().collect();
    let avail_models: Vec<SharedString> = state
        .available_drives
        .iter()
        .map(|d| SharedString::from(format!("{d}\\")))
        .collect();
    ui.set_restore_dialog_available_drives(ModelRc::from(Rc::new(VecModel::from(avail_models))));

    let mut all_valid = true;
    let mut path_items = Vec::with_capacity(state.entries.len());
    for entry in &state.entries {
        let mapped = state
            .item_paths
            .get(&entry.id)
            .cloned()
            .unwrap_or_else(|| entry.original_path.clone());
        let drive_valid = if mapped.trim().is_empty() {
            false
        } else if let Some(drv) = extract_drive_letter(&mapped) {
            avail_set.contains(&drv)
        } else {
            true
        };
        if !drive_valid {
            all_valid = false;
        }
        path_items.push(RestorePathItem {
            id: entry.id as i32,
            category: entry.category.clone().into(),
            label: entry.label.clone().into(),
            original_path: entry.original_path.clone().into(),
            mapped_path: mapped.into(),
            source_drive: entry.source_drive.clone().into(),
            drive_valid,
        });
    }

    let validations = validate_backup_against_drives(&state.entries, &state.available_drives);
    let mut drive_groups = Vec::with_capacity(validations.len());
    for v in validations {
        let target = state
            .drive_targets
            .get(&v.source_drive)
            .cloned()
            .unwrap_or_else(|| v.target_drive.clone());
        let target_idx = state
            .available_drives
            .iter()
            .position(|d| d.eq_ignore_ascii_case(&target))
            .map(|i| i as i32)
            .unwrap_or(-1);
        let group_items_valid = path_items
            .iter()
            .filter(|p| p.source_drive.as_str().eq_ignore_ascii_case(&v.source_drive))
            .all(|p| p.drive_valid);
        let drive_exists = (!target.is_empty() && avail_set.contains(&target)) || group_items_valid;
        if !drive_exists {
            all_valid = false;
        }
        drive_groups.push(RestoreDriveGroup {
            source_drive: v.source_drive.into(),
            target_drive: target.into(),
            target_index: target_idx,
            drive_exists,
            item_count: v.item_count as i32,
        });
    }

    ui.set_restore_dialog_drive_groups(ModelRc::from(Rc::new(VecModel::from(drive_groups))));
    ui.set_restore_dialog_path_items(ModelRc::from(Rc::new(VecModel::from(path_items))));
    ui.set_restore_dialog_can_apply(all_valid);
    ui.set_restore_dialog_error(
        if all_valid {
            ""
        } else {
            "Remap all missing drives or invalid paths before applying restore."
        }
        .into(),
    );
}

pub(crate) fn bind_backup_callbacks(
    ui: &AppWindow,
    db_path: PathBuf,
    active_watcher: Arc<Mutex<Option<DebouncedWatcher>>>,
    suppression: SuppressionSet,
) {
    let pending: Arc<Mutex<Option<PendingRestore>>> = Arc::new(Mutex::new(None));

    // Export backup
    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_export_backup_requested(
        move |settings, watchers, sort_rules, whitelist, history, custom_links| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let Some(save_path) = pick_backup_save_native("symling-backup.json") else {
                return;
            };
            let sel = BackupSelection {
                settings,
                watchers,
                sort_rules,
                whitelist,
                history,
                custom_links,
            };
            let Ok(db) = Db::open(&db_p) else {
                ui.set_settings_status_message("Failed to open database for export.".into());
                return;
            };
            match db.export_backup(&sel) {
                Ok(data) => {
                    let json = data.to_json();
                    match std::fs::write(&save_path, json) {
                        Ok(()) => ui.set_settings_status_message(
                            format!("Backup exported to {save_path}.").into(),
                        ),
                        Err(err) => ui.set_settings_status_message(
                            format!("Failed to write backup file: {err}").into(),
                        ),
                    }
                }
                Err(err) => {
                    ui.set_settings_status_message(format!("Backup export failed: {err}").into());
                }
            }
        },
    );

    // Import & open RestoreDialog
    let ui_weak = ui.as_weak();
    let pending_imp = Arc::clone(&pending);
    ui.on_import_backup_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(open_path) = pick_backup_open_native() else {
            return;
        };
        let raw = match std::fs::read_to_string(&open_path) {
            Ok(s) => s,
            Err(err) => {
                ui.set_settings_status_message(format!("Failed to read backup file: {err}").into());
                return;
            }
        };
        let backup = match BackupData::from_json(&raw) {
            Ok(b) => b,
            Err(err) => {
                ui.set_settings_status_message(format!("Invalid backup JSON: {err}").into());
                return;
            }
        };

        let available_drives = current_available_drives();
        let entries = backup.collect_paths();
        let validations = validate_backup_against_drives(&entries, &available_drives);

        let mut drive_targets = HashMap::new();
        for v in validations {
            drive_targets.insert(v.source_drive, v.target_drive);
        }
        let mut item_paths = HashMap::new();
        for e in &entries {
            item_paths.insert(e.id, e.original_path.clone());
        }

        let summary = format!(
            "Loaded backup v{} ({} path(s) to validate).",
            backup.version,
            entries.len()
        );
        let state = PendingRestore {
            backup,
            available_drives,
            entries,
            drive_targets,
            item_paths,
        };
        sync_restore_dialog_ui(&ui, &state);
        if let Ok(mut guard) = pending_imp.lock() {
            *guard = Some(state);
        }
        ui.set_restore_dialog_summary(summary.into());
        ui.set_restore_dialog_open(true);
    });

    // Drive remap changed
    let ui_weak = ui.as_weak();
    let pending_drv = Arc::clone(&pending);
    ui.on_restore_drive_remap_changed(move |src_drive, target_idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(mut guard) = pending_drv.lock() else { return };
        let Some(ref mut state) = *guard else { return };
        let Ok(idx) = usize::try_from(target_idx) else { return };
        let Some(target_drive) = state.available_drives.get(idx).cloned() else {
            return;
        };
        let src_drv = src_drive.to_string();
        state.drive_targets.insert(src_drv.clone(), target_drive.clone());
        for entry in &state.entries {
            if entry.source_drive.eq_ignore_ascii_case(&src_drv) {
                let remapped = remap_drive_prefix(&entry.original_path, &src_drv, &target_drive);
                state.item_paths.insert(entry.id, remapped);
            }
        }
        sync_restore_dialog_ui(&ui, state);
    });

    // Per-item path text edited
    let ui_weak = ui.as_weak();
    let pending_item = Arc::clone(&pending);
    ui.on_restore_item_path_changed(move |id, new_path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(mut guard) = pending_item.lock() else { return };
        let Some(ref mut state) = *guard else { return };
        state.item_paths.insert(id as usize, new_path.to_string());
        sync_restore_dialog_ui(&ui, state);
    });

    // Per-item Browse...
    let ui_weak = ui.as_weak();
    let pending_browse = Arc::clone(&pending);
    ui.on_restore_item_browse_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(picked) = pick_folder_native("Select Target Folder") else {
            return;
        };
        let Ok(mut guard) = pending_browse.lock() else { return };
        let Some(ref mut state) = *guard else { return };
        state.item_paths.insert(id as usize, picked);
        sync_restore_dialog_ui(&ui, state);
    });

    // Apply Restore
    let ui_weak = ui.as_weak();
    let db_p = db_path;
    let pending_apply = Arc::clone(&pending);
    ui.on_restore_apply_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let taken = {
            let Ok(mut guard) = pending_apply.lock() else {
                return;
            };
            guard.take()
        };
        let Some(state) = taken else { return };

        let mut path_map = HashMap::new();
        for entry in &state.entries {
            if let Some(mapped) = state.item_paths.get(&entry.id) {
                path_map.insert(entry.original_path.clone(), mapped.clone());
            }
        }

        let Ok(db) = Db::open(&db_p) else {
            ui.set_restore_dialog_error("Failed to open database.".into());
            return;
        };

        match db.apply_backup(&state.backup, &path_map) {
            Ok(summary) => {
                ui.set_restore_dialog_open(false);
                refresh_settings_from_db(&ui, &db);
                refresh_symlinks_roots(&ui, &db);
                refresh_custom_links(&ui, &db);
                refresh_watchers(&ui, &db);
                refresh_history(&ui, &db);
                refresh_disks_summary(&ui, &db);
                let _ = sync_watcher(&db_p, &active_watcher, &suppression, ui.as_weak());
                ui.set_settings_status_message(
                    format!(
                        "Restore applied: {} settings, {} watchers, {} rules, {} whitelist, {} custom links.",
                        summary.settings_restored,
                        summary.watchers_restored,
                        summary.sort_rules_restored,
                        summary.whitelist_restored,
                        summary.custom_links_restored
                    )
                    .into(),
                );
            }
            Err(err) => {
                ui.set_restore_dialog_error(format!("Restore failed: {err}").into());
                if let Ok(mut guard) = pending_apply.lock() {
                    *guard = Some(state);
                }
            }
        }
    });
}
