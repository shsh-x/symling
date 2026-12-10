use super::core::format_bytes;
use super::picker::{pick_folder_native, pick_installer_file_native};
use crate::db::Db;
use crate::fs;
use crate::installer;
use crate::{AppWindow, InstallDetectedItem, InstallerRootItem};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

pub(crate) fn set_installer_watch_paths_model(ui: &AppWindow, roots: &[PathBuf]) {
    let detected_model = ui.get_installer_detected_folders();
    let mut counts: HashMap<String, i32> = HashMap::new();
    for i in 0..detected_model.row_count() {
        if let Some(item) = detected_model.row_data(i) {
            *counts.entry(item.root.to_string()).or_insert(0) += 1;
        }
    }
    let existing = ui.get_installer_watch_roots();
    let items: Vec<InstallerRootItem> = roots
        .iter()
        .map(|p| {
            let path_str = p.to_string_lossy().into_owned();
            let detected_count = *counts.get(&path_str).unwrap_or(&0);
            let was_expanded = (0..existing.row_count())
                .filter_map(|i| existing.row_data(i))
                .find(|r| r.path.as_str().eq_ignore_ascii_case(&path_str))
                .map(|r| r.expanded)
                .unwrap_or(false);
            InstallerRootItem {
                path: path_str.into(),
                expanded: was_expanded || detected_count > 0,
                detected_count,
            }
        })
        .collect();
    ui.set_installer_watch_roots(ModelRc::from(Rc::new(VecModel::from(items))));
}

pub(crate) fn refresh_installer_root_counts(ui: &AppWindow) {
    let detected_model = ui.get_installer_detected_folders();
    let mut counts: HashMap<String, i32> = HashMap::new();
    for i in 0..detected_model.row_count() {
        if let Some(item) = detected_model.row_data(i) {
            *counts.entry(item.root.to_string()).or_insert(0) += 1;
        }
    }
    let roots_model = ui.get_installer_watch_roots();
    let updated: Vec<InstallerRootItem> = (0..roots_model.row_count())
        .filter_map(|i| roots_model.row_data(i))
        .map(|mut r| {
            let count = *counts.get(r.path.as_str()).unwrap_or(&0);
            r.detected_count = count;
            if count > 0 {
                r.expanded = true;
            }
            r
        })
        .collect();
    ui.set_installer_watch_roots(ModelRc::from(Rc::new(VecModel::from(updated))));
}

pub(crate) fn detected_to_ui_items(
    folders: Vec<installer::DetectedFolder>,
) -> Vec<InstallDetectedItem> {
    folders
        .into_iter()
        .map(|f| {
            let (status_kind, status_text) = if f.is_whitelisted {
                ("whitelisted", "Whitelisted")
            } else if f.is_reparse_point {
                ("linked", "Linked")
            } else {
                ("normal", "Normal")
            };
            let target_path = if f.is_reparse_point {
                fs::read_junction_target(&f.path)
                    .ok()
                    .flatten()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            InstallDetectedItem {
                name: f.name.into(),
                path: f.path.to_string_lossy().into_owned().into(),
                root: f.root.to_string_lossy().into_owned().into(),
                target_path: target_path.into(),
                size_text: format_bytes(f.size_bytes).into(),
                file_count_text: format!("{} files", f.file_count).into(),
                status_kind: status_kind.into(),
                status_text: status_text.into(),
                is_reparse_point: f.is_reparse_point,
                is_whitelisted: f.is_whitelisted,
            }
        })
        .collect()
}

/// Syncs a single detected folder item in `installer-detected-folders` after a
/// `Move & Link...` or `Whitelist` action from `ContextMenu` / `MoveDialog`.
pub(crate) fn sync_installer_detected_item(ui: &AppWindow, db: &Db, folder_path: &str) {
    let model = ui.get_installer_detected_folders();
    if model.row_count() == 0 {
        return;
    }
    let path_obj = Path::new(folder_path);
    let is_wl = db.is_whitelisted(folder_path).unwrap_or(false);
    let target_opt = fs::read_junction_target(path_obj).ok().flatten();
    let is_linked = target_opt.is_some();

    let mut changed = false;
    let updated: Vec<InstallDetectedItem> = (0..model.row_count())
        .filter_map(|i| model.row_data(i))
        .map(|mut item| {
            if item.path.as_str().eq_ignore_ascii_case(folder_path) {
                changed = true;
                item.is_whitelisted = is_wl;
                item.is_reparse_point = is_linked;
                item.target_path = target_opt
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default()
                    .into();
                if is_wl {
                    item.status_kind = "whitelisted".into();
                    item.status_text = "Whitelisted".into();
                } else if is_linked {
                    item.status_kind = "linked".into();
                    item.status_text = "Linked".into();
                } else {
                    item.status_kind = "normal".into();
                    item.status_text = "Normal".into();
                }
            }
            item
        })
        .collect();

    if changed {
        ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
    }
}

pub(crate) fn bind_installer_callbacks(ui: &AppWindow, db_path: PathBuf) {
    if let Ok(db) = Db::open(&db_path) {
        let roots = installer::load_install_watch_roots(&db);
        set_installer_watch_paths_model(ui, &roots);
    }

    let active_session: Arc<Mutex<Option<installer::InstallSession>>> = Arc::new(Mutex::new(None));

    // Toggle root expand (blocked while review items remain under that root)
    let ui_weak = ui.as_weak();
    ui.on_installer_toggle_root_expanded(move |idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_installer_watch_roots();
        let Ok(target_idx) = usize::try_from(idx) else {
            return;
        };
        let updated: Vec<InstallerRootItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .enumerate()
            .map(|(i, mut r)| {
                if i == target_idx && r.detected_count == 0 {
                    r.expanded = !r.expanded;
                }
                r
            })
            .collect();
        ui.set_installer_watch_roots(ModelRc::from(Rc::new(VecModel::from(updated))));
    });

    // Add watched path via native folder picker
    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_installer_add_watch_path_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(picked) = pick_folder_native("Select a folder to monitor during installation")
        else {
            return;
        };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_installer_status_message("Failed to open database.".into());
            return;
        };
        let mut roots = installer::load_install_watch_roots(&db);
        if roots
            .iter()
            .any(|p| p.to_string_lossy().eq_ignore_ascii_case(&picked))
        {
            ui.set_installer_status_message("Path is already in the watched list.".into());
            return;
        }
        roots.push(PathBuf::from(&picked));
        match installer::save_install_watch_roots(&db, &roots) {
            Ok(()) => {
                set_installer_watch_paths_model(&ui, &roots);
                ui.set_installer_status_message(format!("Added watched path: {picked}").into());
            }
            Err(err) => {
                ui.set_installer_status_message(
                    format!("Failed to save watched paths: {err}").into(),
                );
            }
        }
    });

    // Remove watched path
    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_installer_remove_watch_path_requested(move |idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_installer_status_message("Failed to open database.".into());
            return;
        };
        let mut roots = installer::load_install_watch_roots(&db);
        let Ok(index) = usize::try_from(idx) else {
            return;
        };
        if index >= roots.len() {
            return;
        }
        let removed = roots.remove(index);
        match installer::save_install_watch_roots(&db, &roots) {
            Ok(()) => {
                set_installer_watch_paths_model(&ui, &roots);
                ui.set_installer_status_message(
                    format!("Removed watched path: {}", removed.display()).into(),
                );
            }
            Err(err) => {
                ui.set_installer_status_message(
                    format!("Failed to save watched paths: {err}").into(),
                );
            }
        }
    });

    // Reset watched paths to defaults
    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_installer_reset_defaults_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_installer_status_message("Failed to open database.".into());
            return;
        };
        let defaults = installer::default_install_watch_roots();
        match installer::save_install_watch_roots(&db, &defaults) {
            Ok(()) => {
                set_installer_watch_paths_model(&ui, &defaults);
                ui.set_installer_status_message("Reset watched paths to Windows defaults.".into());
            }
            Err(err) => {
                ui.set_installer_status_message(format!("Failed to reset defaults: {err}").into());
            }
        }
    });

    // Launch installer via native .exe/.msi picker and start watching
    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    let session_launch = Arc::clone(&active_session);
    ui.on_installer_launch_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(picked) = pick_installer_file_native() else {
            return;
        };
        let installer_path = PathBuf::from(&picked);
        if !installer_path.is_file() {
            ui.set_installer_status_message(
                format!("Installer file not found: {}", installer_path.display()).into(),
            );
            return;
        }

        let roots = match Db::open(&db_p) {
            Ok(db) => installer::load_install_watch_roots(&db),
            Err(err) => {
                ui.set_installer_status_message(format!("Failed to open database: {err}").into());
                return;
            }
        };
        let root_count = roots.len();

        let session = match installer::InstallSession::start(&installer_path, roots) {
            Ok(s) => s,
            Err(err) => {
                ui.set_installer_status_message(format!("Failed to launch installer: {err}").into());
                return;
            }
        };

        {
            let Ok(mut guard) = session_launch.lock() else {
                ui.set_installer_status_message("Session lock poisoned.".into());
                return;
            };
            *guard = Some(session);
        }

        let file_name = installer_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| picked.clone());

        ui.set_installer_session_active(true);
        ui.set_installer_session_exited(false);
        ui.set_installer_has_reviewed(false);
        ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::default())));
        refresh_installer_root_counts(&ui);
        ui.set_installer_session_status_text(
            format!("Running {file_name} — monitoring {root_count} path(s)...").into(),
        );
        ui.set_installer_status_message("".into());

        // Poll child exit status in background until exited or session closed
        let ui_poll = ui.as_weak();
        let session_poll = Arc::clone(&session_launch);
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let exited = {
                let Ok(mut guard) = session_poll.lock() else {
                    break;
                };
                let Some(ref mut s) = *guard else { break };
                s.has_exited()
            };
            if exited {
                let _ = ui_poll.upgrade_in_event_loop(move |ui| {
                    if ui.get_installer_session_active() {
                        ui.set_installer_session_exited(true);
                        ui.set_installer_session_status_text(
                            "Installer process exited. Click Finish & Review to inspect changes."
                                .into(),
                        );
                    }
                });
                break;
            }
        });
    });

    // Finish & Review
    let ui_weak = ui.as_weak();
    let db_p = db_path;
    let session_finish = Arc::clone(&active_session);
    ui.on_installer_finish_review_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let taken = {
            let Ok(mut guard) = session_finish.lock() else {
                return;
            };
            guard.take()
        };
        let Some(mut session) = taken else {
            ui.set_installer_session_active(false);
            return;
        };

        ui.set_installer_is_busy(true);
        ui.set_installer_status_message(
            "Scanning watched paths for new or modified folders...".into(),
        );

        let ui_done = ui.as_weak();
        let db_thread = db_p.clone();
        std::thread::spawn(move || {
            let result = Db::open(&db_thread)
                .map(|db| session.finish_and_collect(&db))
                .map_err(|e| e.to_string());

            let _ = ui_done.upgrade_in_event_loop(move |ui| {
                ui.set_installer_is_busy(false);
                ui.set_installer_session_active(false);
                ui.set_installer_session_exited(false);
                ui.set_installer_has_reviewed(true);
                match result {
                    Ok(folders) => {
                        let count = folders.len();
                        let items = detected_to_ui_items(folders);
                        ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(
                            items,
                        ))));
                        refresh_installer_root_counts(&ui);
                        ui.set_installer_status_message(
                            format!("Review complete: {count} new or modified folder(s) detected.")
                                .into(),
                        );
                    }
                    Err(err) => {
                        ui.set_installer_status_message(
                            format!("Failed to collect review results: {err}").into(),
                        );
                    }
                }
            });
        });
    });

    // Cancel session
    let ui_weak = ui.as_weak();
    let session_cancel = Arc::clone(&active_session);
    ui.on_installer_cancel_session_requested(move || {
        if let Ok(mut guard) = session_cancel.lock() {
            guard.take();
        }
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_installer_session_active(false);
            ui.set_installer_session_exited(false);
            ui.set_installer_session_status_text("".into());
            ui.set_installer_status_message("Install & Watch session cancelled.".into());
        }
    });
}
