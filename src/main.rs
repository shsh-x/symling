#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod db;
mod disks;
mod engine;
mod fs;
mod installer;
mod watcher;
mod win11;

use db::{action_kind, match_kind, tx_kind, tx_status, watch_mode, Db};
use slint::winit_030::WinitWindowAccessor;
use slint::{Model, ModelRc, SharedString, VecModel};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use watcher::{DebouncedWatcher, SuppressionSet};

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let is_demo = std::env::args().any(|a| a == "--demo");
    let ui = AppWindow::new()?;
    let is_dark = ui.global::<Theme>().get_is_dark();

    let disk_entries = disks::list_disks();
    let default_target_base = disk_entries
        .iter()
        .find(|d| d.drive_type == "Fixed" && !d.letter.starts_with('C'))
        .map(|d| format!("{}\\SymlingStore", d.letter))
        .unwrap_or_else(|| "D:\\SymlingStore".to_string());

    let disk_items: Vec<DiskInfo> = disk_entries
        .into_iter()
        .map(|d| DiskInfo {
            letter: d.letter.into(),
            name: d.name.into(),
            drive_type: d.drive_type.into(),
            filesystem: d.filesystem.into(),
            used_text: d.used_text.into(),
            total_text: d.total_text.into(),
            free_text: d.free_text.into(),
            usage_ratio: d.usage_ratio,
            usage_percent: d.usage_percent.into(),
            has_space: d.has_space,
        })
        .collect();
    ui.set_disks(ModelRc::from(Rc::new(VecModel::from(disk_items))));

    if is_demo {
        setup_demo_mode(&ui);
    } else {
        setup_live_mode(&ui, default_target_base);
    }

    let ui_active = ui.as_weak();
    let ui_max = ui.as_weak();
    let ui_hover = ui.as_weak();
    let ui_pressed = ui.as_weak();
    let ui_min = ui.as_weak();
    let ui_toggle_max = ui.as_weak();
    let ui_close = ui.as_weak();

    let _hook = win11::CbtHookGuard::install(
        is_dark,
        win11::Win11Callbacks {
            on_active: Box::new(move |active| {
                let _ = ui_active.upgrade_in_event_loop(move |ui| {
                    if ui.get_is_active() != active {
                        ui.set_is_active(active);
                    }
                });
            }),
            on_maximized: Box::new(move |is_max| {
                let _ = ui_max.upgrade_in_event_loop(move |ui| {
                    if ui.get_is_maximized() != is_max {
                        ui.set_is_maximized(is_max);
                    }
                });
            }),
            on_hover: Box::new(move |min, max, close| {
                let _ = ui_hover.upgrade_in_event_loop(move |ui| {
                    if ui.get_titlebar_min_hover() != min {
                        ui.set_titlebar_min_hover(min);
                    }
                    if ui.get_titlebar_max_hover() != max {
                        ui.set_titlebar_max_hover(max);
                    }
                    if ui.get_titlebar_close_hover() != close {
                        ui.set_titlebar_close_hover(close);
                    }
                });
            }),
            on_pressed: Box::new(move |min, max, close| {
                let _ = ui_pressed.upgrade_in_event_loop(move |ui| {
                    if ui.get_titlebar_min_pressed() != min {
                        ui.set_titlebar_min_pressed(min);
                    }
                    if ui.get_titlebar_max_pressed() != max {
                        ui.set_titlebar_max_pressed(max);
                    }
                    if ui.get_titlebar_close_pressed() != close {
                        ui.set_titlebar_close_pressed(close);
                    }
                });
            }),
            on_minimize: Box::new(move || {
                let _ = ui_min.upgrade_in_event_loop(|ui| {
                    ui.window().with_winit_window(|winit_win| {
                        winit_win.set_minimized(true);
                    });
                });
            }),
            on_toggle_maximize: Box::new(move || {
                let _ = ui_toggle_max.upgrade_in_event_loop(|ui| {
                    ui.window().with_winit_window(|winit_win| {
                        winit_win.set_maximized(!winit_win.is_maximized());
                    });
                });
            }),
            on_close: Box::new(move || {
                let _ = ui_close.upgrade_in_event_loop(|ui| {
                    let _ = ui.hide();
                });
            }),
        },
    );

    let ui_weak = ui.as_weak();
    ui.on_request_drag(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.window().with_winit_window(|winit_win| {
                let _ = winit_win.drag_window();
            });
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_request_minimize(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.window().with_winit_window(|winit_win| {
                winit_win.set_minimized(true);
            });
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_request_toggle_maximize(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.window().with_winit_window(|winit_win| {
                winit_win.set_maximized(!winit_win.is_maximized());
            });
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_request_close(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let _ = ui.hide();
        }
    });

    ui.run()
}

fn setup_live_mode(ui: &AppWindow, default_target_base: String) {
    let db_path = resolve_db_path();
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let roaming = std::env::var("APPDATA").unwrap_or_default();
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();

    ui.set_symlinks_selected_preset("roaming".into());
    ui.set_symlinks_root_path(roaming.clone().into());
    ui.set_settings_db_path(db_path.to_string_lossy().into_owned().into());
    ui.set_settings_app_version(env!("CARGO_PKG_VERSION").into());

    let mut effective_target_base = default_target_base;
    if let Ok(db) = Db::open(&db_path) {
        refresh_overview(ui, &db);
        refresh_watchers(ui, &db);
        if let Ok(Some(saved)) = db.get_setting("default_target_dir") {
            let trimmed = saved.trim();
            if !trimmed.is_empty() {
                effective_target_base = trimmed.to_string();
            }
        }
    }
    ui.set_symlinks_target_base_dir(effective_target_base.clone().into());
    ui.set_settings_default_target_dir(effective_target_base.clone().into());
    ui.set_installer_target_base_dir(effective_target_base.clone().into());
    ui.set_watchers_new_rule_target_dir(format!("{effective_target_base}\\Sorted").into());

    let suppression = SuppressionSet::default();
    let active_watcher: Arc<Mutex<Option<DebouncedWatcher>>> = Arc::new(Mutex::new(None));
    if let Err(err) = sync_watcher(&db_path, &active_watcher, &suppression, ui.as_weak()) {
        ui.set_watchers_status_message(format!("Watcher startup warning: {err}").into());
    }

    let ui_weak = ui.as_weak();
    let db_path_settings = db_path.clone();
    ui.on_save_default_target_dir(move |dir| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = dir.trim().to_string();
        if trimmed.is_empty() {
            ui.set_settings_status_message("Enter a valid target directory.".into());
            return;
        }
        match Db::open(&db_path_settings).and_then(|db| db.set_setting("default_target_dir", &trimmed)) {
            Ok(()) => {
                ui.set_settings_default_target_dir(trimmed.clone().into());
                ui.set_symlinks_target_base_dir(trimmed.clone().into());
                ui.set_installer_target_base_dir(trimmed.clone().into());
                ui.set_settings_status_message(
                    format!("Saved default target directory: {trimmed}").into(),
                );
            }
            Err(err) => {
                ui.set_settings_status_message(format!("Failed to save setting: {err}").into());
            }
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_select_symlink_preset(move |preset| {
        if let Some(ui) = ui_weak.upgrade() {
            let path = match preset.as_str() {
                "local" => local.clone(),
                _ => roaming.clone(),
            };
            ui.set_symlinks_root_path(path.into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_path_scan = db_path.clone();
    ui.on_scan_symlinks_requested(move |root_path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let root_str = root_path.trim().to_string();
        if root_str.is_empty() {
            ui.set_symlinks_status_banner("Enter a folder path to scan.".into());
            return;
        }
        ui.set_symlinks_is_busy(true);
        ui.set_symlinks_status_banner("".into());

        let ui_done = ui.as_weak();
        let db_path_thread = db_path_scan.clone();
        std::thread::spawn(move || {
            let result = scan_folders_with_status(&db_path_thread, Path::new(&root_str));
            let _ = ui_done.upgrade_in_event_loop(move |ui| {
                ui.set_symlinks_is_busy(false);
                match result {
                    Ok(items) => {
                        let count = items.len();
                        ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(items))));
                        ui.set_symlinks_status_banner(
                            format!("Scanned {count} folder(s) in {root_str}.").into(),
                        );
                    }
                    Err(err) => {
                        ui.set_symlinks_status_banner(format!("Scan failed: {err}").into());
                    }
                }
            });
        });
    });

    let ui_weak = ui.as_weak();
    let db_path_move = db_path.clone();
    ui.on_move_and_link_requested(move |src_path, target_base| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let src = PathBuf::from(src_path.as_str());
        let base_str = target_base.trim().to_string();
        if base_str.is_empty() {
            ui.set_symlinks_status_banner("Specify a target store directory first.".into());
            return;
        }
        let Some(folder_name) = src.file_name() else {
            ui.set_symlinks_status_banner("Invalid source folder path.".into());
            return;
        };
        let dst = Path::new(&base_str).join(folder_name);
        let root_str = ui.get_symlinks_root_path().to_string();

        ui.set_symlinks_is_busy(true);
        ui.set_symlinks_status_banner(
            format!("Moving {} -> {}...", src.display(), dst.display()).into(),
        );

        let ui_done = ui.as_weak();
        let db_path_thread = db_path_move.clone();
        std::thread::spawn(move || {
            let outcome = (|| -> Result<i64, String> {
                let db = Db::open(&db_path_thread).map_err(|e| e.to_string())?;
                if let Some(parent) = dst.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                engine::execute_move_and_link(&db, &src, &dst).map_err(|e| e.to_string())
            })();

            let rescanned = if !root_str.is_empty() {
                scan_folders_with_status(&db_path_thread, Path::new(&root_str)).ok()
            } else {
                None
            };

            let _ = ui_done.upgrade_in_event_loop(move |ui| {
                ui.set_symlinks_is_busy(false);
                match outcome {
                    Ok(tx_id) => {
                        ui.set_symlinks_status_banner(
                            format!("Moved & linked (tx #{tx_id}): {} -> {}", src.display(), dst.display())
                                .into(),
                        );
                    }
                    Err(err) => {
                        ui.set_symlinks_status_banner(format!("Move & Link failed: {err}").into());
                    }
                }
                if let Some(items) = rescanned {
                    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(items))));
                }
                if let Ok(db) = Db::open(&db_path_thread) {
                    refresh_overview(&ui, &db);
                }
            });
        });
    });

    let ui_weak = ui.as_weak();
    let db_path_wl = db_path.clone();
    ui.on_toggle_whitelist_requested(move |folder_path, currently_wl| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let path_str = folder_path.to_string();
        let Ok(db) = Db::open(&db_path_wl) else {
            ui.set_symlinks_status_banner("Failed to open database.".into());
            return;
        };

        let res = if currently_wl {
            db.remove_whitelist(&path_str).map(|_| ())
        } else {
            db.add_whitelist(&path_str, true, "Whitelisted from UI").map(|_| ())
        };

        if let Err(err) = res {
            ui.set_symlinks_status_banner(format!("Whitelist update failed: {err}").into());
            return;
        }

        let new_wl = !currently_wl;
        let model = ui.get_symlinks_folders();
        let mut updated: Vec<SymlinkFolderItem> = Vec::with_capacity(model.row_count());
        for i in 0..model.row_count() {
            if let Some(mut item) = model.row_data(i) {
                if item.path.as_str() == path_str {
                    item.is_whitelisted = new_wl;
                    if new_wl {
                        item.status_kind = "whitelisted".into();
                        item.status_text = "Whitelisted".into();
                    } else if !item.is_junction && !item.is_locked {
                        item.status_kind = "normal".into();
                        item.status_text = "Normal".into();
                    }
                }
                updated.push(item);
            }
        }
        ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
        refresh_overview(&ui, &db);
    });

    let ui_weak = ui.as_weak();
    let db_path_undo = db_path.clone();
    ui.on_undo_last_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let root_str = ui.get_symlinks_root_path().to_string();
        ui.set_symlinks_is_busy(true);
        ui.set_overview_status_message("Rolling back last transaction...".into());

        let ui_done = ui.as_weak();
        let db_path_thread = db_path_undo.clone();
        std::thread::spawn(move || {
            let outcome = (|| -> Result<(), String> {
                let db = Db::open(&db_path_thread).map_err(|e| e.to_string())?;
                engine::undo_last_tx(&db).map_err(|e| e.to_string())
            })();

            let rescanned = if !root_str.is_empty() {
                scan_folders_with_status(&db_path_thread, Path::new(&root_str)).ok()
            } else {
                None
            };

            let _ = ui_done.upgrade_in_event_loop(move |ui| {
                ui.set_symlinks_is_busy(false);
                match outcome {
                    Ok(()) => {
                        ui.set_overview_status_message(
                            "Last transaction rolled back successfully.".into(),
                        );
                    }
                    Err(err) => {
                        ui.set_overview_status_message(format!("Undo failed: {err}").into());
                    }
                }
                if let Some(items) = rescanned {
                    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(items))));
                }
                if let Ok(db) = Db::open(&db_path_thread) {
                    refresh_overview(&ui, &db);
                }
            });
        });
    });

    bind_watcher_callbacks(ui, db_path.clone(), active_watcher, suppression);
    bind_installer_callbacks(ui, db_path);
}

fn setup_demo_mode(ui: &AppWindow) {
    ui.set_overview_is_demo(true);
    ui.set_symlinks_selected_preset("roaming".into());
    ui.set_symlinks_root_path("C:\\Users\\Administrator\\AppData\\Roaming".into());
    ui.set_symlinks_target_base_dir("D:\\SymlingStore".into());
    ui.set_settings_default_target_dir("D:\\SymlingStore".into());
    ui.set_settings_db_path("C:\\Users\\Administrator\\AppData\\Local\\Symling\\symling.db".into());
    ui.set_settings_app_version(env!("CARGO_PKG_VERSION").into());
    ui.set_symlinks_status_banner(
        "Demo mode (--demo): showing extreme paths, 0 B, 150 GB, Locked, Junction, and Whitelisted states."
            .into(),
    );

    let demo_folders = vec![
        SymlinkFolderItem {
            name: "SuperLongApplicationVendorNameThatExceedsNormalColumnWidths_EnterpriseEdition_v2026.12_Build99887766".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\SuperLongCompanyName\\ExtremelyNestedSubfolderStructure\\Cache\\Telemetry\\v4\\Profiles\\Default\\LocalStorage\\IndexedDB\\https_app.example.internal_0.indexeddb.leveldb".into(),
            size_text: "150.0 GB".into(),
            file_count_text: "1,428,571 files".into(),
            status_kind: "normal".into(),
            status_text: "Normal".into(),
            is_junction: false,
            is_whitelisted: false,
            is_locked: false,
        },
        SymlinkFolderItem {
            name: "Google\\Chrome\\User Data".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\Google\\Chrome\\User Data".into(),
            size_text: "12.8 GB".into(),
            file_count_text: "45,102 files".into(),
            status_kind: "locked".into(),
            status_text: "Locked: chrome.exe, crashpad_handler.exe".into(),
            is_junction: false,
            is_whitelisted: false,
            is_locked: true,
        },
        SymlinkFolderItem {
            name: "NVIDIA".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\NVIDIA".into(),
            size_text: "4.2 GB".into(),
            file_count_text: "1,240 files".into(),
            status_kind: "junction".into(),
            status_text: "Junction -> D:\\SymlingStore\\Local\\NVIDIA".into(),
            is_junction: true,
            is_whitelisted: false,
            is_locked: false,
        },
        SymlinkFolderItem {
            name: "1Password".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\1Password".into(),
            size_text: "248.5 MB".into(),
            file_count_text: "312 files".into(),
            status_kind: "whitelisted".into(),
            status_text: "Whitelisted".into(),
            is_junction: false,
            is_whitelisted: true,
            is_locked: false,
        },
        SymlinkFolderItem {
            name: "VeryLongJunctionTargetTest_AudioWorkstationPlugins_VST3_Bundle".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\VeryLongJunctionTargetTest_AudioWorkstationPlugins_VST3_Bundle".into(),
            size_text: "0 B".into(),
            file_count_text: "0 files".into(),
            status_kind: "junction".into(),
            status_text: "Junction -> E:\\ExternalNVMe\\VeryLongStoreDirectoryName\\AudioWorkstationPlugins\\VST3\\Bundle\\Cache".into(),
            is_junction: true,
            is_whitelisted: false,
            is_locked: false,
        },
        SymlinkFolderItem {
            name: "EmptyCacheFolder".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\EmptyCacheFolder".into(),
            size_text: "0 B".into(),
            file_count_text: "0 files".into(),
            status_kind: "normal".into(),
            status_text: "Normal".into(),
            is_junction: false,
            is_whitelisted: false,
            is_locked: false,
        },
    ];
    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(demo_folders))));

    let demo_txs = vec![
        TxSummaryItem {
            id: 42,
            timestamp_text: "2026-12-09 18:40".into(),
            kind_text: "Move & Link".into(),
            status_text: "Committed".into(),
            status_kind: "committed".into(),
            summary_text: "C:\\Users\\Administrator\\AppData\\Local\\NVIDIA -> D:\\SymlingStore\\Local\\NVIDIA".into(),
        },
        TxSummaryItem {
            id: 41,
            timestamp_text: "2026-12-09 17:15".into(),
            kind_text: "Move & Link".into(),
            status_text: "Committed".into(),
            status_kind: "committed".into(),
            summary_text: "C:\\Users\\Administrator\\AppData\\Roaming\\VeryLongJunctionTargetTest_AudioWorkstationPlugins_VST3_Bundle -> E:\\ExternalNVMe\\VeryLongStoreDirectoryName\\AudioWorkstationPlugins\\VST3\\Bundle\\Cache".into(),
        },
        TxSummaryItem {
            id: 40,
            timestamp_text: "2026-12-09 16:02".into(),
            kind_text: "Move & Link".into(),
            status_text: "Rolled Back".into(),
            status_kind: "rolled_back".into(),
            summary_text: "C:\\Users\\Administrator\\AppData\\Roaming\\Spotify -> D:\\SymlingStore\\Spotify".into(),
        },
        TxSummaryItem {
            id: 39,
            timestamp_text: "2026-12-09 15:20".into(),
            kind_text: "Move & Link".into(),
            status_text: "Failed".into(),
            status_kind: "failed".into(),
            summary_text: "C:\\Users\\Administrator\\AppData\\Local\\Google\\Chrome\\User Data (Locked by chrome.exe)".into(),
        },
    ];

    ui.set_overview_moved_count(2);
    ui.set_overview_moved_size_text("154.2 GB".into());
    ui.set_overview_whitelisted_count(3);
    ui.set_overview_can_undo(true);
    ui.set_overview_recent_txs(ModelRc::from(Rc::new(VecModel::from(demo_txs))));

    let ui_weak = ui.as_weak();
    ui.on_select_symlink_preset(move |preset| {
        if let Some(ui) = ui_weak.upgrade() {
            let p = if preset.as_str() == "local" {
                "C:\\Users\\Administrator\\AppData\\Local"
            } else {
                "C:\\Users\\Administrator\\AppData\\Roaming"
            };
            ui.set_symlinks_root_path(p.into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_scan_symlinks_requested(move |root| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_symlinks_status_banner(
                format!("Demo mode: simulated scan of {} (real disk untouched).", root).into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_move_and_link_requested(move |src_path, dst_base| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let folder_name = Path::new(src_path.as_str())
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Folder".to_string());
        let dst = format!("{}\\{}", dst_base.trim_end_matches('\\'), folder_name);

        let model = ui.get_symlinks_folders();
        let mut updated = Vec::with_capacity(model.row_count());
        for i in 0..model.row_count() {
            if let Some(mut item) = model.row_data(i) {
                if item.path == src_path {
                    item.is_junction = true;
                    item.status_kind = "junction".into();
                    item.status_text = format!("Junction -> {dst}").into();
                }
                updated.push(item);
            }
        }
        ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
        ui.set_overview_moved_count(ui.get_overview_moved_count() + 1);
        ui.set_overview_can_undo(true);
        ui.set_symlinks_status_banner(
            format!("Demo mode: simulated Move & Link {src_path} -> {dst}.").into(),
        );

        let tx_model = ui.get_overview_recent_txs();
        let next_id = tx_model.row_data(0).map(|t| t.id + 1).unwrap_or(1);
        let mut txs = Vec::with_capacity(tx_model.row_count() + 1);
        txs.push(TxSummaryItem {
            id: next_id,
            timestamp_text: "2026-12-09 18:55".into(),
            kind_text: "Move & Link".into(),
            status_text: "Committed".into(),
            status_kind: "committed".into(),
            summary_text: format!("{src_path} -> {dst}").into(),
        });
        for i in 0..tx_model.row_count() {
            if let Some(tx) = tx_model.row_data(i) {
                txs.push(tx);
            }
        }
        ui.set_overview_recent_txs(ModelRc::from(Rc::new(VecModel::from(txs))));
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_whitelist_requested(move |folder_path, currently_wl| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let new_wl = !currently_wl;
        let model = ui.get_symlinks_folders();
        let mut updated = Vec::with_capacity(model.row_count());
        for i in 0..model.row_count() {
            if let Some(mut item) = model.row_data(i) {
                if item.path == folder_path {
                    item.is_whitelisted = new_wl;
                    if new_wl {
                        item.status_kind = "whitelisted".into();
                        item.status_text = "Whitelisted".into();
                    } else if !item.is_junction && !item.is_locked {
                        item.status_kind = "normal".into();
                        item.status_text = "Normal".into();
                    }
                }
                updated.push(item);
            }
        }
        ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
        let delta = if new_wl { 1 } else { -1 };
        ui.set_overview_whitelisted_count((ui.get_overview_whitelisted_count() + delta).max(0));
    });

    let ui_weak = ui.as_weak();
    ui.on_undo_last_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let tx_model = ui.get_overview_recent_txs();
        let mut updated = Vec::with_capacity(tx_model.row_count());
        let mut undone_id: Option<i32> = None;
        let mut has_remaining_committed = false;

        for i in 0..tx_model.row_count() {
            if let Some(mut tx) = tx_model.row_data(i) {
                if undone_id.is_none() && tx.status_kind.as_str() == "committed" {
                    tx.status_kind = "rolled_back".into();
                    tx.status_text = "Rolled Back".into();
                    undone_id = Some(tx.id);
                } else if tx.status_kind.as_str() == "committed" {
                    has_remaining_committed = true;
                }
                updated.push(tx);
            }
        }
        ui.set_overview_recent_txs(ModelRc::from(Rc::new(VecModel::from(updated))));
        ui.set_overview_can_undo(has_remaining_committed);
        if let Some(id) = undone_id {
            ui.set_overview_moved_count((ui.get_overview_moved_count() - 1).max(0));
            ui.set_overview_status_message(
                format!("Demo mode: simulated Undo for transaction #{id}.").into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_save_default_target_dir(move |dir| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = dir.trim().to_string();
        if trimmed.is_empty() {
            ui.set_settings_status_message("Enter a valid target directory.".into());
            return;
        }
        ui.set_settings_default_target_dir(trimmed.clone().into());
        ui.set_symlinks_target_base_dir(trimmed.clone().into());
        ui.set_installer_target_base_dir(trimmed.clone().into());
        ui.set_settings_status_message(
            format!("Demo mode: updated default target directory to {trimmed} (not saved to disk).")
                .into(),
        );
    });

    setup_demo_watchers(ui);
    setup_demo_installer(ui);
}

fn resolve_db_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.is_empty() {
            return PathBuf::from(local).join("Symling").join("symling.db");
        }
    }
    PathBuf::from("symling.db")
}

fn scan_folders_with_status(db_path: &Path, root: &Path) -> Result<Vec<SymlinkFolderItem>, String> {
    let db = Db::open(db_path).map_err(|e| e.to_string())?;
    let entries = fs::scan_dir(root).map_err(|e| e.to_string())?;

    let mut items = Vec::with_capacity(entries.len());
    for entry in entries {
        let path_str = entry.path.to_string_lossy().into_owned();
        let is_whitelisted = db.is_whitelisted(&path_str).unwrap_or(false);
        let is_junction = entry.is_reparse_point;

        let locks = if !is_junction && !is_whitelisted {
            fs::check_locks(&entry.path).unwrap_or_default()
        } else {
            Vec::new()
        };
        let is_locked = !locks.is_empty();

        let (status_kind, status_text) = if is_junction {
            let target = entry
                .target_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "unknown".to_string());
            ("junction", format!("Junction -> {target}"))
        } else if is_whitelisted {
            ("whitelisted", "Whitelisted".to_string())
        } else if is_locked {
            ("locked", format!("Locked: {}", locks.join(", ")))
        } else {
            ("normal", "Normal".to_string())
        };

        items.push(SymlinkFolderItem {
            name: entry.name.into(),
            path: path_str.into(),
            size_text: format_bytes(entry.size_bytes).into(),
            file_count_text: format!("{} files", entry.file_count).into(),
            status_kind: status_kind.into(),
            status_text: status_text.into(),
            is_junction,
            is_whitelisted,
            is_locked,
        });
    }

    Ok(items)
}

fn refresh_overview(ui: &AppWindow, db: &Db) {
    let moved_count = db.count_committed_tx().unwrap_or(0) as i32;
    let whitelisted_count = db.list_whitelist().map(|v| v.len() as i32).unwrap_or(0);
    let can_undo = db.get_last_committed_tx().ok().flatten().is_some();

    let recent_txs: Vec<TxSummaryItem> = db
        .list_recent_tx(10)
        .unwrap_or_default()
        .into_iter()
        .map(|tx| {
            let summary = summarize_tx(db, tx.id);
            let (status_kind, status_text) = match tx.status {
                tx_status::COMMITTED => ("committed", "Committed"),
                tx_status::ROLLED_BACK => ("rolled_back", "Rolled Back"),
                tx_status::FAILED => ("failed", "Failed"),
                _ => ("pending", "Pending"),
            };
            let kind_text = match tx.kind {
                tx_kind::MOVE_AND_LINK => "Move & Link",
                tx_kind::MOVE_ONLY => "Move Only",
                tx_kind::RESTORE_LINK => "Restore Link",
                tx_kind::AUTO_SORT => "Auto Sort",
                _ => "Operation",
            };
            TxSummaryItem {
                id: tx.id as i32,
                timestamp_text: format_unix_ts(tx.ts).into(),
                kind_text: kind_text.into(),
                status_text: status_text.into(),
                status_kind: status_kind.into(),
                summary_text: summary.into(),
            }
        })
        .collect();

    ui.set_overview_moved_count(moved_count);
    ui.set_overview_moved_size_text(SharedString::default());
    ui.set_overview_whitelisted_count(whitelisted_count);
    ui.set_overview_can_undo(can_undo);
    ui.set_overview_recent_txs(ModelRc::from(Rc::new(VecModel::from(recent_txs))));
}

fn summarize_tx(db: &Db, tx_id: i64) -> String {
    let Ok(ops) = db.get_tx_ops(tx_id) else {
        return format!("Transaction #{tx_id}");
    };
    if let Some(op) = ops.first() {
        let src = op
            .src_id
            .and_then(|id| db.get_path(id).ok().flatten())
            .unwrap_or_default();
        let dst = op
            .dst_id
            .and_then(|id| db.get_path(id).ok().flatten())
            .unwrap_or_default();
        if !src.is_empty() && !dst.is_empty() {
            return format!("{src} -> {dst}");
        }
        if !src.is_empty() {
            return src;
        }
    }
    format!("Transaction #{tx_id}")
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn format_unix_ts(ts: i64) -> String {
    let secs = ts.max(0);
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;

    // Howard Hinnant's civil-from-days algorithm (UTC)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    format!("{year:04}-{m:02}-{d:02} {hour:02}:{minute:02}")
}

fn bind_watcher_callbacks(
    ui: &AppWindow,
    db_path: PathBuf,
    active_watcher: Arc<Mutex<Option<DebouncedWatcher>>>,
    suppression: SuppressionSet,
) {
    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    let watcher_ref = Arc::clone(&active_watcher);
    let sup_ref = suppression.clone();
    ui.on_add_watch_root_requested(move |path, is_active| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = path.trim().to_string();
        if trimmed.is_empty() {
            ui.set_watchers_status_message("Enter a folder path to watch.".into());
            return;
        }
        let mode = if is_active {
            watch_mode::ACTIVE_WATCHER
        } else {
            watch_mode::MANUAL
        };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_watchers_status_message("Failed to open database.".into());
            return;
        };
        if let Err(err) = db.add_watch_root(&trimmed, mode) {
            ui.set_watchers_status_message(format!("Failed to add watched folder: {err}").into());
            return;
        }
        ui.set_watchers_new_root_path("".into());
        refresh_watchers(&ui, &db);
        if let Err(err) = sync_watcher(&db_p, &watcher_ref, &sup_ref, ui.as_weak()) {
            ui.set_watchers_status_message(format!("Folder added, watcher warning: {err}").into());
        } else {
            ui.set_watchers_status_message(format!("Added watched folder: {trimmed}").into());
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
    ui.on_remove_watch_root_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_watchers_status_message("Failed to open database.".into());
            return;
        };
        if let Err(err) = db.remove_watch_root(id as i64) {
            ui.set_watchers_status_message(format!("Failed to remove watched folder: {err}").into());
            return;
        }
        refresh_watchers(&ui, &db);
        if let Err(err) = sync_watcher(&db_p, &watcher_ref, &sup_ref, ui.as_weak()) {
            ui.set_watchers_status_message(format!("Removed folder, watcher warning: {err}").into());
        } else {
            ui.set_watchers_status_message("Removed watched folder and its associated rules.".into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_add_sort_rule_requested(
        move |name, root_idx, match_idx, pattern, target_dir, action_idx, prio_text| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let name_str = name.trim().to_string();
            let pattern_str = pattern.trim().to_string();
            let target_str = target_dir.trim().to_string();
            if name_str.is_empty() || pattern_str.is_empty() || target_str.is_empty() {
                ui.set_watchers_status_message(
                    "Enter rule name, pattern, and target directory.".into(),
                );
                return;
            }
            let priority = prio_text.trim().parse::<i64>().unwrap_or(100);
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
                ui.set_watchers_status_message("Failed to open database.".into());
                return;
            };
            let roots = db.list_watch_roots().unwrap_or_default();
            let Some(root) = roots.get(root_idx.max(0) as usize) else {
                ui.set_watchers_status_message("Select a valid watched folder first.".into());
                return;
            };

            if let Err(err) = db.add_sort_rule(
                &name_str,
                root.id,
                priority,
                match_k,
                &pattern_str,
                &target_str,
                action_k,
            ) {
                ui.set_watchers_status_message(format!("Failed to add rule: {err}").into());
                return;
            }
            ui.set_watchers_new_rule_name("".into());
            ui.set_watchers_new_rule_pattern("".into());
            refresh_watchers(&ui, &db);
            ui.set_watchers_status_message(format!("Added auto-sort rule: {name_str}").into());
        },
    );

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_toggle_sort_rule_enabled_requested(move |id, enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_watchers_status_message("Failed to open database.".into());
            return;
        };
        if let Err(err) = db.set_sort_rule_enabled(id as i64, enabled) {
            ui.set_watchers_status_message(format!("Failed to update rule: {err}").into());
            return;
        }
        refresh_watchers(&ui, &db);
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.clone();
    ui.on_remove_sort_rule_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_watchers_status_message("Failed to open database.".into());
            return;
        };
        if let Err(err) = db.remove_sort_rule(id as i64) {
            ui.set_watchers_status_message(format!("Failed to remove rule: {err}").into());
            return;
        }
        refresh_watchers(&ui, &db);
        ui.set_watchers_status_message("Removed auto-sort rule.".into());
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path;
    let sup_ref = suppression;
    ui.on_run_rules_now_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_watchers_is_busy(true);
        ui.set_watchers_status_message("Running auto-sort rules across watched folders...".into());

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
                                format!("Run Rules Now finished: {applied} item(s) sorted.").into(),
                            );
                        } else {
                            ui.set_watchers_status_message(
                                format!(
                                    "Run Rules Now finished: {applied} sorted, {errors} failed."
                                )
                                .into(),
                            );
                        }
                    }
                    Err(err) => {
                        ui.set_watchers_status_message(
                            format!("Run Rules Now failed: {err}").into(),
                        );
                    }
                }
                if let Ok(db) = Db::open(&db_thread) {
                    refresh_overview(&ui, &db);
                }
            });
        });
    });
}

fn refresh_watchers(ui: &AppWindow, db: &Db) {
    let roots = db.list_watch_roots().unwrap_or_default();
    let mut root_path_by_id = HashMap::with_capacity(roots.len());
    let mut root_labels = Vec::with_capacity(roots.len());
    let root_items: Vec<WatchRootItem> = roots
        .into_iter()
        .map(|wr| {
            root_path_by_id.insert(wr.id, wr.path.clone());
            root_labels.push(SharedString::from(wr.path.as_str()));
            let is_active = wr.mode == watch_mode::ACTIVE_WATCHER;
            WatchRootItem {
                id: wr.id as i32,
                path: wr.path.into(),
                enabled: wr.enabled,
                is_active,
                mode_text: if is_active {
                    "Active Watcher".into()
                } else {
                    "Manual".into()
                },
            }
        })
        .collect();

    let rules = db.list_all_sort_rules().unwrap_or_default();
    let rule_items: Vec<SortRuleItem> = rules
        .into_iter()
        .map(|r| {
            let root_path = root_path_by_id
                .get(&r.root_id)
                .cloned()
                .unwrap_or_else(|| format!("Root #{}", r.root_id));
            let match_kind_text = match r.match_kind {
                match_kind::FILE_EXT => "File Extension",
                match_kind::SIZE_GT_MB => "Size > MB",
                _ => "Folder Glob",
            };
            let action_kind_text = match r.action_kind {
                action_kind::MOVE_ONLY => "Move Only",
                _ => "Move & Link",
            };
            SortRuleItem {
                id: r.id as i32,
                name: r.name.into(),
                root_id: r.root_id as i32,
                root_path: root_path.into(),
                priority: r.priority as i32,
                match_kind_text: match_kind_text.into(),
                pattern: r.pattern.into(),
                target_dir: r.target_dir.into(),
                action_kind_text: action_kind_text.into(),
                enabled: r.enabled,
            }
        })
        .collect();

    let label_count = root_labels.len() as i32;
    if label_count == 0 {
        ui.set_watchers_new_rule_root_index(0);
    } else if ui.get_watchers_new_rule_root_index() >= label_count {
        ui.set_watchers_new_rule_root_index(label_count - 1);
    }

    ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(root_items))));
    ui.set_watchers_root_labels(ModelRc::from(Rc::new(VecModel::from(root_labels))));
    ui.set_watchers_rules(ModelRc::from(Rc::new(VecModel::from(rule_items))));
}

fn sync_watcher(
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
                        refresh_overview(&ui, &db);
                    }
                });
            }
        }
    });

    Ok(())
}

fn process_watched_entry(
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

fn run_all_rules_now(db_path: &Path, suppression: &SuppressionSet) -> Result<(usize, usize), String> {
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

fn entry_size_bytes(path: &Path) -> u64 {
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

fn setup_demo_watchers(ui: &AppWindow) {
    ui.set_watchers_new_rule_target_dir("D:\\SymlingStore\\Sorted".into());
    ui.set_watchers_status_message(
        "Demo mode (--demo): showing sample watched folders and auto-sort rules.".into(),
    );

    let demo_roots = vec![
        WatchRootItem {
            id: 1,
            path: "C:\\Users\\Administrator\\Downloads".into(),
            enabled: true,
            is_active: true,
            mode_text: "Active Watcher".into(),
        },
        WatchRootItem {
            id: 2,
            path: "C:\\Users\\Administrator\\AppData\\Local\\Temp".into(),
            enabled: true,
            is_active: false,
            mode_text: "Manual".into(),
        },
    ];
    let demo_labels: Vec<SharedString> = demo_roots.iter().map(|r| r.path.clone()).collect();
    let demo_rules = vec![
        SortRuleItem {
            id: 1,
            name: "Archive Large Installers".into(),
            root_id: 1,
            root_path: "C:\\Users\\Administrator\\Downloads".into(),
            priority: 10,
            match_kind_text: "File Extension".into(),
            pattern: "iso".into(),
            target_dir: "D:\\SymlingStore\\ISOs".into(),
            action_kind_text: "Move Only".into(),
            enabled: true,
        },
        SortRuleItem {
            id: 2,
            name: "Offload Cache Folders".into(),
            root_id: 2,
            root_path: "C:\\Users\\Administrator\\AppData\\Local\\Temp".into(),
            priority: 20,
            match_kind_text: "Folder Glob".into(),
            pattern: "*Cache*".into(),
            target_dir: "D:\\SymlingStore\\TempCaches".into(),
            action_kind_text: "Move & Link".into(),
            enabled: true,
        },
    ];

    ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(demo_roots))));
    ui.set_watchers_root_labels(ModelRc::from(Rc::new(VecModel::from(demo_labels))));
    ui.set_watchers_rules(ModelRc::from(Rc::new(VecModel::from(demo_rules))));

    let ui_weak = ui.as_weak();
    ui.on_add_watch_root_requested(move |path, is_active| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = path.trim().to_string();
        if trimmed.is_empty() {
            ui.set_watchers_status_message("Enter a folder path to watch.".into());
            return;
        }
        let model = ui.get_watchers_roots();
        let next_id = (0..model.row_count())
            .filter_map(|i| model.row_data(i).map(|r| r.id))
            .max()
            .unwrap_or(0)
            + 1;
        let mut items: Vec<WatchRootItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .collect();
        items.push(WatchRootItem {
            id: next_id,
            path: trimmed.clone().into(),
            enabled: true,
            is_active,
            mode_text: if is_active {
                "Active Watcher".into()
            } else {
                "Manual".into()
            },
        });
        let labels: Vec<SharedString> = items.iter().map(|r| r.path.clone()).collect();
        ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(items))));
        ui.set_watchers_root_labels(ModelRc::from(Rc::new(VecModel::from(labels))));
        ui.set_watchers_new_root_path("".into());
        ui.set_watchers_status_message(
            format!("Demo mode: added watched folder {trimmed}.").into(),
        );
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_watch_root_enabled_requested(move |id, enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_watchers_roots();
        let items: Vec<WatchRootItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .map(|mut r| {
                if r.id == id {
                    r.enabled = enabled;
                }
                r
            })
            .collect();
        ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(items))));
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_watch_root_mode_requested(move |id, is_active| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_watchers_roots();
        let items: Vec<WatchRootItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .map(|mut r| {
                if r.id == id {
                    r.is_active = is_active;
                    r.mode_text = if is_active {
                        "Active Watcher".into()
                    } else {
                        "Manual".into()
                    };
                }
                r
            })
            .collect();
        ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(items))));
    });

    let ui_weak = ui.as_weak();
    ui.on_remove_watch_root_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_watchers_roots();
        let items: Vec<WatchRootItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .filter(|r| r.id != id)
            .collect();
        let labels: Vec<SharedString> = items.iter().map(|r| r.path.clone()).collect();
        let rules_model = ui.get_watchers_rules();
        let rules: Vec<SortRuleItem> = (0..rules_model.row_count())
            .filter_map(|i| rules_model.row_data(i))
            .filter(|r| r.root_id != id)
            .collect();
        ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(items))));
        ui.set_watchers_root_labels(ModelRc::from(Rc::new(VecModel::from(labels))));
        ui.set_watchers_rules(ModelRc::from(Rc::new(VecModel::from(rules))));
        ui.set_watchers_new_rule_root_index(0);
        ui.set_watchers_status_message("Demo mode: removed watched folder.".into());
    });

    let ui_weak = ui.as_weak();
    ui.on_add_sort_rule_requested(
        move |name, root_idx, match_idx, pattern, target_dir, action_idx, prio_text| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let name_str = name.trim().to_string();
            let pattern_str = pattern.trim().to_string();
            let target_str = target_dir.trim().to_string();
            if name_str.is_empty() || pattern_str.is_empty() || target_str.is_empty() {
                ui.set_watchers_status_message(
                    "Enter rule name, pattern, and target directory.".into(),
                );
                return;
            }
            let roots_model = ui.get_watchers_roots();
            let Some(root) = roots_model.row_data(root_idx.max(0) as usize) else {
                ui.set_watchers_status_message("Select a valid watched folder first.".into());
                return;
            };
            let rules_model = ui.get_watchers_rules();
            let next_id = (0..rules_model.row_count())
                .filter_map(|i| rules_model.row_data(i).map(|r| r.id))
                .max()
                .unwrap_or(0)
                + 1;
            let mut rules: Vec<SortRuleItem> = (0..rules_model.row_count())
                .filter_map(|i| rules_model.row_data(i))
                .collect();
            rules.push(SortRuleItem {
                id: next_id,
                name: name_str.clone().into(),
                root_id: root.id,
                root_path: root.path,
                priority: prio_text.trim().parse::<i32>().unwrap_or(100),
                match_kind_text: match match_idx {
                    1 => "File Extension".into(),
                    2 => "Size > MB".into(),
                    _ => "Folder Glob".into(),
                },
                pattern: pattern_str.into(),
                target_dir: target_str.into(),
                action_kind_text: match action_idx {
                    1 => "Move Only".into(),
                    _ => "Move & Link".into(),
                },
                enabled: true,
            });
            ui.set_watchers_rules(ModelRc::from(Rc::new(VecModel::from(rules))));
            ui.set_watchers_new_rule_name("".into());
            ui.set_watchers_new_rule_pattern("".into());
            ui.set_watchers_status_message(format!("Demo mode: added rule {name_str}.").into());
        },
    );

    let ui_weak = ui.as_weak();
    ui.on_toggle_sort_rule_enabled_requested(move |id, enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_watchers_rules();
        let rules: Vec<SortRuleItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .map(|mut r| {
                if r.id == id {
                    r.enabled = enabled;
                }
                r
            })
            .collect();
        ui.set_watchers_rules(ModelRc::from(Rc::new(VecModel::from(rules))));
    });

    let ui_weak = ui.as_weak();
    ui.on_remove_sort_rule_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_watchers_rules();
        let rules: Vec<SortRuleItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .filter(|r| r.id != id)
            .collect();
        ui.set_watchers_rules(ModelRc::from(Rc::new(VecModel::from(rules))));
        ui.set_watchers_status_message("Demo mode: removed rule.".into());
    });

    let ui_weak = ui.as_weak();
    ui.on_run_rules_now_requested(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_watchers_status_message(
                "Demo mode: simulated Run Rules Now (real disk untouched).".into(),
            );
        }
    });
}

fn set_installer_watch_paths_model(ui: &AppWindow, roots: &[PathBuf]) {
    let items: Vec<SharedString> = roots
        .iter()
        .map(|p| SharedString::from(p.to_string_lossy().into_owned()))
        .collect();
    ui.set_installer_watch_paths(ModelRc::from(Rc::new(VecModel::from(items))));
}

fn detected_to_ui_items(folders: Vec<installer::DetectedFolder>) -> Vec<InstallDetectedItem> {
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

fn bind_installer_callbacks(ui: &AppWindow, db_path: PathBuf) {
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

fn setup_demo_installer(ui: &AppWindow) {
    let demo_roots = vec![
        PathBuf::from("C:\\Users\\Administrator\\AppData\\Roaming"),
        PathBuf::from("C:\\Users\\Administrator\\AppData\\Local"),
        PathBuf::from("C:\\Users\\Administrator\\AppData\\LocalLow"),
        PathBuf::from("C:\\Users\\Administrator\\Documents"),
        PathBuf::from("C:\\ProgramData"),
    ];
    set_installer_watch_paths_model(ui, &demo_roots);
    ui.set_installer_target_base_dir("D:\\SymlingStore".into());
    ui.set_installer_path(
        "C:\\Users\\Administrator\\Downloads\\CreativeSuiteSetup_v2026.exe".into(),
    );
    ui.set_installer_has_reviewed(true);
    ui.set_installer_status_message(
        "Demo mode: showing simulated post-install review results.".into(),
    );

    let demo_detected = vec![
        InstallDetectedItem {
            name: "CreativeSuite".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\CreativeSuite".into(),
            root: "C:\\Users\\Administrator\\AppData\\Local".into(),
            size_text: "3.4 GB".into(),
            file_count_text: "1,842 files".into(),
            status_text: "New / Modified".into(),
            is_reparse_point: false,
            is_whitelisted: false,
        },
        InstallDetectedItem {
            name: "CreativeSuite\\Plug-ins\\VeryLongAssetCacheDirectoryName_2026".into(),
            path: "C:\\ProgramData\\CreativeSuite\\Plug-ins\\VeryLongAssetCacheDirectoryName_2026".into(),
            root: "C:\\ProgramData".into(),
            size_text: "820.5 MB".into(),
            file_count_text: "412 files".into(),
            status_text: "New / Modified".into(),
            is_reparse_point: false,
            is_whitelisted: false,
        },
        InstallDetectedItem {
            name: "CreativeSuiteLicensing".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\CreativeSuiteLicensing".into(),
            root: "C:\\Users\\Administrator\\AppData\\Roaming".into(),
            size_text: "4.2 MB".into(),
            file_count_text: "18 files".into(),
            status_text: "Whitelisted".into(),
            is_reparse_point: false,
            is_whitelisted: true,
        },
    ];
    ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(demo_detected))));

    let ui_weak = ui.as_weak();
    ui.on_installer_add_watch_path_requested(move |raw| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let model = ui.get_installer_watch_paths();
        let mut items: Vec<SharedString> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .collect();
        if !items.iter().any(|s| s.as_str().eq_ignore_ascii_case(&trimmed)) {
            items.push(trimmed.clone().into());
            ui.set_installer_watch_paths(ModelRc::from(Rc::new(VecModel::from(items))));
            ui.set_installer_new_watch_path("".into());
            ui.set_installer_status_message(format!("Demo mode: added watched path {trimmed}.").into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_installer_remove_watch_path_requested(move |idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_installer_watch_paths();
        let mut items: Vec<SharedString> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .collect();
        if let Ok(index) = usize::try_from(idx) {
            if index < items.len() {
                items.remove(index);
                ui.set_installer_watch_paths(ModelRc::from(Rc::new(VecModel::from(items))));
                ui.set_installer_status_message("Demo mode: removed watched path.".into());
            }
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_installer_reset_defaults_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        set_installer_watch_paths_model(
            &ui,
            &[
                PathBuf::from("C:\\Users\\Administrator\\AppData\\Roaming"),
                PathBuf::from("C:\\Users\\Administrator\\AppData\\Local"),
                PathBuf::from("C:\\Users\\Administrator\\AppData\\LocalLow"),
                PathBuf::from("C:\\Users\\Administrator\\Documents"),
                PathBuf::from("C:\\ProgramData"),
            ],
        );
        ui.set_installer_status_message("Demo mode: reset watched paths to defaults.".into());
    });

    let ui_weak = ui.as_weak();
    ui.on_installer_launch_requested(move |path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_installer_session_active(true);
        ui.set_installer_session_exited(false);
        ui.set_installer_session_status_text(
            format!("Demo mode: simulating active session for {path}").into(),
        );
        ui.set_installer_status_message("".into());
    });

    let ui_weak = ui.as_weak();
    ui.on_installer_finish_review_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_installer_session_active(false);
        ui.set_installer_has_reviewed(true);
        ui.set_installer_status_message("Demo mode: review finished.".into());
    });

    let ui_weak = ui.as_weak();
    ui.on_installer_cancel_session_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_installer_session_active(false);
        ui.set_installer_session_exited(false);
        ui.set_installer_status_message("Demo mode: session cancelled.".into());
    });

    let ui_weak = ui.as_weak();
    ui.on_installer_move_and_link_requested(move |src_path, dst_base| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let name = Path::new(src_path.as_str())
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dst = format!("{}\\{name}", dst_base.trim());
        let model = ui.get_installer_detected_folders();
        let updated: Vec<InstallDetectedItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .map(|mut item| {
                if item.path == src_path {
                    item.is_reparse_point = true;
                    item.status_text = format!("Junction -> {dst}").into();
                }
                item
            })
            .collect();
        ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
        ui.set_installer_status_message(format!("Demo mode: simulated Move & Link -> {dst}").into());
    });

    let ui_weak = ui.as_weak();
    ui.on_installer_whitelist_requested(move |folder_path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_installer_detected_folders();
        let updated: Vec<InstallDetectedItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .map(|mut item| {
                if item.path == folder_path {
                    item.is_whitelisted = true;
                    item.status_text = "Whitelisted".into();
                }
                item
            })
            .collect();
        ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
        ui.set_installer_status_message(format!("Demo mode: whitelisted {folder_path}").into());
    });
}
