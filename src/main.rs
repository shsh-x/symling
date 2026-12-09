#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod db;
mod disks;
mod engine;
mod fs;
mod watcher;
mod win11;

use db::{tx_kind, tx_status, Db};
use slint::winit_030::WinitWindowAccessor;
use slint::{Model, ModelRc, SharedString, VecModel};
use std::path::{Path, PathBuf};
use std::rc::Rc;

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
        if let Ok(Some(saved)) = db.get_setting("default_target_dir") {
            let trimmed = saved.trim();
            if !trimmed.is_empty() {
                effective_target_base = trimmed.to_string();
            }
        }
    }
    ui.set_symlinks_target_base_dir(effective_target_base.clone().into());
    ui.set_settings_default_target_dir(effective_target_base.into());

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
    let db_path_undo = db_path;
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
        ui.set_settings_status_message(
            format!("Demo mode: updated default target directory to {trimmed} (not saved to disk).")
                .into(),
        );
    });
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
