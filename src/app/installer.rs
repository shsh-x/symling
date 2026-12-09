use super::core::{format_bytes, refresh_overview};
use crate::db::Db;
use crate::engine;
use crate::installer;
use crate::{AppWindow, InstallDetectedItem};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

pub(crate) fn set_installer_watch_paths_model(ui: &AppWindow, roots: &[PathBuf]) {
    let items: Vec<SharedString> = roots
        .iter()
        .map(|p| SharedString::from(p.to_string_lossy().into_owned()))
        .collect();
    ui.set_installer_watch_paths(ModelRc::from(Rc::new(VecModel::from(items))));
}

pub(crate) fn detected_to_ui_items(folders: Vec<installer::DetectedFolder>) -> Vec<InstallDetectedItem> {
    folders
        .into_iter()
        .map(|f| {
            let status_text = if f.is_whitelisted {
                "Whitelisted".to_string()
            } else if f.is_reparse_point {
                "Junction / Symlink".to_string()
            } else {
                "New / Modified".to_string()
            };
            InstallDetectedItem {
                name: f.name.into(),
                path: f.path.to_string_lossy().into_owned().into(),
                root: f.root.to_string_lossy().into_owned().into(),
                size_text: format_bytes(f.size_bytes).into(),
                file_count_text: format!("{} files", f.file_count).into(),
                status_text: status_text.into(),
                is_reparse_point: f.is_reparse_point,
                is_whitelisted: f.is_whitelisted,
            }
        })
        .collect()
}

pub(crate) fn bind_installer_callbacks(ui: &AppWindow, db_path: PathBuf) {
    if let Ok(db) = Db::open(&db_path) {
        let roots = installer::load_install_watch_roots(&db);
        set_installer_watch_paths_model(ui, &roots);
    }

    let active_session: Arc<Mutex<Option<installer::InstallSession>>> = Arc::new(Mutex::new(None));

    // Add watched path
    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_installer_add_watch_path_requested(move |raw_path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = raw_path.trim().to_string();
        if trimmed.is_empty() {
            ui.set_installer_status_message("Enter a folder path to watch.".into());
            return;
        }
        let Ok(db) = Db::open(&db_p) else {
            ui.set_installer_status_message("Failed to open database.".into());
            return;
        };
        let mut roots = installer::load_install_watch_roots(&db);
        if roots
            .iter()
            .any(|p| p.to_string_lossy().eq_ignore_ascii_case(&trimmed))
        {
            ui.set_installer_status_message("Path is already in the watched list.".into());
            return;
        }
        roots.push(PathBuf::from(&trimmed));
        match installer::save_install_watch_roots(&db, &roots) {
            Ok(()) => {
                set_installer_watch_paths_model(&ui, &roots);
                ui.set_installer_new_watch_path("".into());
                ui.set_installer_status_message(format!("Added watched path: {trimmed}").into());
            }
            Err(err) => {
                ui.set_installer_status_message(format!("Failed to save watched paths: {err}").into());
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
        let Ok(index) = usize::try_from(idx) else { return };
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
                ui.set_installer_status_message(format!("Failed to save watched paths: {err}").into());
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

    // Launch installer and start watching
    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    let session_launch = Arc::clone(&active_session);
    ui.on_installer_launch_requested(move |raw_installer| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = raw_installer.trim().to_string();
        if trimmed.is_empty() {
            ui.set_installer_status_message("Specify an .exe or .msi installer path.".into());
            return;
        }
        let installer_path = PathBuf::from(&trimmed);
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
            .unwrap_or_else(|| trimmed.clone());

        ui.set_installer_session_active(true);
        ui.set_installer_session_exited(false);
        ui.set_installer_has_reviewed(false);
        ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::default())));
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
                let Ok(mut guard) = session_poll.lock() else { break };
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
    let db_p = db_path.clone();
    let session_finish = Arc::clone(&active_session);
    ui.on_installer_finish_review_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let taken = {
            let Ok(mut guard) = session_finish.lock() else { return };
            guard.take()
        };
        let Some(mut session) = taken else {
            ui.set_installer_session_active(false);
            return;
        };

        ui.set_installer_is_busy(true);
        ui.set_installer_status_message("Scanning watched paths for new or modified folders...".into());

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
                        ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(items))));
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

    // Move & Link detected folder
    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_installer_move_and_link_requested(move |src_path, target_base| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let src = PathBuf::from(src_path.as_str());
        let base_str = target_base.trim().to_string();
        if base_str.is_empty() {
            ui.set_installer_status_message("Specify a target store directory first.".into());
            return;
        }
        let Some(folder_name) = src.file_name() else {
            ui.set_installer_status_message("Invalid folder path.".into());
            return;
        };
        let dst = Path::new(&base_str).join(folder_name);

        ui.set_installer_is_busy(true);
        ui.set_installer_status_message(
            format!("Moving {} -> {}...", src.display(), dst.display()).into(),
        );

        let ui_done = ui.as_weak();
        let db_thread = db_p.clone();
        std::thread::spawn(move || {
            let outcome = (|| -> Result<i64, String> {
                let db = Db::open(&db_thread).map_err(|e| e.to_string())?;
                if let Some(parent) = dst.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                engine::execute_move_and_link(&db, &src, &dst).map_err(|e| e.to_string())
            })();

            let _ = ui_done.upgrade_in_event_loop(move |ui| {
                ui.set_installer_is_busy(false);
                match outcome {
                    Ok(tx_id) => {
                        let src_str = src.to_string_lossy().into_owned();
                        let model = ui.get_installer_detected_folders();
                        let updated: Vec<InstallDetectedItem> = (0..model.row_count())
                            .filter_map(|i| model.row_data(i))
                            .map(|mut item| {
                                if item.path.as_str() == src_str {
                                    item.is_reparse_point = true;
                                    item.status_text = format!("Junction -> {}", dst.display()).into();
                                }
                                item
                            })
                            .collect();
                        ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
                        ui.set_installer_status_message(
                            format!("Moved & linked (tx #{tx_id}): {} -> {}", src.display(), dst.display())
                                .into(),
                        );
                        if let Ok(db) = Db::open(&db_thread) {
                            refresh_overview(&ui, &db);
                        }
                    }
                    Err(err) => {
                        ui.set_installer_status_message(format!("Move & Link failed: {err}").into());
                    }
                }
            });
        });
    });

    // Whitelist detected folder
    let ui_weak = ui.as_weak();
    let db_p = db_path;
    ui.on_installer_whitelist_requested(move |folder_path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let path_str = folder_path.to_string();
        let Ok(db) = Db::open(&db_p) else {
            ui.set_installer_status_message("Failed to open database.".into());
            return;
        };
        if let Err(err) = db.add_whitelist(&path_str, true, "Whitelisted from Install & Watch") {
            ui.set_installer_status_message(format!("Whitelist update failed: {err}").into());
            return;
        }
        let model = ui.get_installer_detected_folders();
        let updated: Vec<InstallDetectedItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .map(|mut item| {
                if item.path.as_str() == path_str {
                    item.is_whitelisted = true;
                    item.status_text = "Whitelisted".into();
                }
                item
            })
            .collect();
        ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
        ui.set_installer_status_message(format!("Whitelisted: {path_str}").into());
        refresh_overview(&ui, &db);
    });
}

