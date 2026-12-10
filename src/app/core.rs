use super::confirm::ConfirmState;
use super::installer::bind_installer_callbacks;
use super::watchers::{bind_watcher_callbacks, refresh_watchers, sync_watcher};
use crate::db::{Db, tx_kind, tx_status};
use crate::engine;
use crate::fs;
use crate::watcher::{DebouncedWatcher, SuppressionSet};
use crate::{AppWindow, SymlinkFolderItem, Theme, TxSummaryItem};
use raw_window_handle::HasWindowHandle;
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

pub(crate) fn setup_live_mode(ui: &AppWindow, default_target_base: String) {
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
    let mut auto_start_watchers = true;
    let mut confirm_destructive = true;
    let mut theme_index = 0i32;

    if let Ok(db) = Db::open(&db_path) {
        refresh_overview(ui, &db);
        refresh_watchers(ui, &db);
        if let Ok(Some(saved)) = db.get_setting("default_target_dir") {
            let trimmed = saved.trim();
            if !trimmed.is_empty() {
                effective_target_base = trimmed.to_string();
            }
        }
        if let Ok(Some(val)) = db.get_setting("auto_start_watchers") {
            auto_start_watchers = !matches!(val.trim().to_ascii_lowercase().as_str(), "false" | "0" | "no");
        }
        if let Ok(Some(val)) = db.get_setting("confirm_destructive_actions") {
            confirm_destructive = !matches!(val.trim().to_ascii_lowercase().as_str(), "false" | "0" | "no");
        }
        if let Ok(Some(val)) = db.get_setting("app_theme") {
            theme_index = match val.trim().to_ascii_lowercase().as_str() {
                "light" => 1,
                "dark" => 2,
                _ => 0,
            };
        }
    }
    ui.set_symlinks_target_base_dir(effective_target_base.clone().into());
    ui.set_settings_default_target_dir(effective_target_base.clone().into());
    ui.set_settings_auto_start_watchers(auto_start_watchers);
    ui.set_settings_confirm_destructive_actions(confirm_destructive);
    ui.set_settings_theme_index(theme_index);
    sync_system_accent(ui);
    ui.invoke_apply_theme(theme_index);
    ui.set_installer_target_base_dir(effective_target_base.clone().into());
    ui.set_watchers_new_rule_target_dir(format!("{effective_target_base}\\Sorted").into());

    let confirm = ConfirmState::default();
    confirm.bind(ui);

    let suppression = SuppressionSet::default();
    let active_watcher: Arc<Mutex<Option<DebouncedWatcher>>> = Arc::new(Mutex::new(None));
    if auto_start_watchers {
        if let Err(err) = sync_watcher(&db_path, &active_watcher, &suppression, ui.as_weak()) {
            ui.set_watchers_status_message(format!("Watcher startup warning: {err}").into());
        }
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
    let db_path_auto_watch = db_path.clone();
    let watcher_ref_setting = Arc::clone(&active_watcher);
    let sup_ref_setting = suppression.clone();
    ui.on_toggle_auto_start_watchers(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = if enabled { "true" } else { "false" };
        if let Err(err) = Db::open(&db_path_auto_watch).and_then(|db| db.set_setting("auto_start_watchers", val)) {
            ui.set_settings_status_message(format!("Failed to save setting: {err}").into());
            return;
        }
        if enabled {
            if let Err(err) = sync_watcher(&db_path_auto_watch, &watcher_ref_setting, &sup_ref_setting, ui.as_weak()) {
                ui.set_settings_status_message(format!("Saved setting, watcher warning: {err}").into());
            } else {
                ui.set_settings_status_message("Auto-start watchers enabled.".into());
            }
        } else {
            if let Ok(mut guard) = watcher_ref_setting.lock() {
                *guard = None;
            }
            ui.set_settings_status_message("Auto-start watchers disabled.".into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_path_confirm = db_path.clone();
    ui.on_toggle_confirm_destructive_actions(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = if enabled { "true" } else { "false" };
        if let Err(err) = Db::open(&db_path_confirm).and_then(|db| db.set_setting("confirm_destructive_actions", val)) {
            ui.set_settings_status_message(format!("Failed to save setting: {err}").into());
        } else {
            ui.set_settings_status_message(
                if enabled {
                    "Confirmation prompts enabled for destructive actions."
                } else {
                    "Confirmation prompts disabled."
                }
                .into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    let db_path_theme = db_path.clone();
    ui.on_theme_changed(move |idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = match idx {
            1 => "light",
            2 => "dark",
            _ => "auto",
        };
        if let Err(err) = Db::open(&db_path_theme).and_then(|db| db.set_setting("app_theme", val)) {
            ui.set_settings_status_message(format!("Failed to save theme: {err}").into());
        } else {
            sync_dwm_theme(&ui);
            ui.set_settings_status_message(format!("Theme set to {val}.").into());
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
    let confirm_move = confirm.clone();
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
        let detail = format!("{}\n-> {}", src.display(), dst.display());
        let db_path_run = db_path_move.clone();
        confirm_move.confirm_or_run(
            &ui,
            "Move & Link Folder",
            "Move this folder to the target store and replace it with an NTFS Junction?",
            &detail,
            "Move & Link",
            move |ui| {
                spawn_move_and_link(ui, &db_path_run, src, dst);
            },
        );
    });

    let ui_weak = ui.as_weak();
    let db_path_wl = db_path.clone();
    let confirm_wl = confirm.clone();
    ui.on_toggle_whitelist_requested(move |folder_path, currently_wl| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let path_str = folder_path.to_string();
        let Ok(db) = Db::open(&db_path_wl) else {
            ui.set_symlinks_status_banner("Failed to open database.".into());
            return;
        };

        if currently_wl {
            if let Err(err) = db.remove_whitelist(&path_str) {
                ui.set_symlinks_status_banner(format!("Whitelist update failed: {err}").into());
                return;
            }
            update_symlink_whitelist_row(&ui, &db, &path_str, false);
            return;
        }

        let src_path = Path::new(&path_str);
        let tx_id = engine::find_committed_tx_for_src(&db, src_path)
            .ok()
            .flatten();
        let junction_target = fs::read_junction_target(src_path).ok().flatten();

        if tx_id.is_some() || junction_target.is_some() {
            let detail = match (junction_target, tx_id) {
                (Some(t), Some(id)) => {
                    format!("{path_str}\nTarget: {} (tx #{id})", t.display())
                }
                (Some(t), None) => format!("{path_str}\nTarget: {}", t.display()),
                (None, Some(id)) => format!("{path_str} (tx #{id})"),
                (None, None) => path_str.clone(),
            };
            let db_restore = db_path_wl.clone();
            let path_restore = path_str.clone();
            let db_only = db_path_wl.clone();
            let path_only = path_str.clone();
            confirm_wl.ask_choice(
                &ui,
                "Folder is Already Linked",
                "This folder is currently an NTFS Junction. Restore the folder back to its original location before whitelisting, or whitelist the link as-is?",
                &detail,
                "Restore folder & Whitelist",
                "Whitelist only",
                move |ui| {
                    spawn_restore_and_whitelist(ui, &db_restore, path_restore);
                },
                move |ui| {
                    if let Ok(db) = Db::open(&db_only) {
                        if let Err(err) = db.add_whitelist(&path_only, true, "Whitelisted from UI") {
                            ui.set_symlinks_status_banner(
                                format!("Whitelist update failed: {err}").into(),
                            );
                            return;
                        }
                        update_symlink_whitelist_row(ui, &db, &path_only, true);
                    }
                },
            );
            return;
        }

        if let Err(err) = db.add_whitelist(&path_str, true, "Whitelisted from UI") {
            ui.set_symlinks_status_banner(format!("Whitelist update failed: {err}").into());
            return;
        }
        update_symlink_whitelist_row(&ui, &db, &path_str, true);
    });

    let ui_weak = ui.as_weak();
    let db_path_undo = db_path.clone();
    let confirm_undo_last = confirm.clone();
    ui.on_undo_last_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let detail = Db::open(&db_path_undo)
            .ok()
            .and_then(|db| {
                db.get_last_committed_tx()
                    .ok()
                    .flatten()
                    .map(|tx| format!("#{} · {}", tx.id, summarize_tx(&db, tx.id)))
            })
            .unwrap_or_else(|| "Most recent committed transaction".to_string());
        let db_run = db_path_undo.clone();
        confirm_undo_last.confirm_or_run(
            &ui,
            "Undo Last Transaction",
            "Restore files back to their original location and remove the junction?",
            &detail,
            "Undo Transaction",
            move |ui| {
                spawn_undo(ui, &db_run, None);
            },
        );
    });

    let ui_weak = ui.as_weak();
    let db_path_undo_tx = db_path.clone();
    let confirm_undo_tx = confirm.clone();
    ui.on_undo_tx(move |tx_id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let detail = Db::open(&db_path_undo_tx)
            .ok()
            .map(|db| summarize_tx(&db, i64::from(tx_id)))
            .unwrap_or_else(|| format!("Transaction #{tx_id}"));
        let db_run = db_path_undo_tx.clone();
        confirm_undo_tx.confirm_or_run(
            &ui,
            &format!("Undo Transaction #{tx_id}"),
            "Restore files back to their original location and remove the junction?",
            &detail,
            "Undo Transaction",
            move |ui| {
                spawn_undo(ui, &db_run, Some(i64::from(tx_id)));
            },
        );
    });

    bind_watcher_callbacks(ui, db_path.clone(), active_watcher, suppression, confirm.clone());
    bind_installer_callbacks(ui, db_path, confirm);
}

fn spawn_move_and_link(ui: &AppWindow, db_path: &Path, src: PathBuf, dst: PathBuf) {
    let root_str = ui.get_symlinks_root_path().to_string();
    ui.set_symlinks_is_busy(true);
    ui.set_symlinks_status_banner(
        format!("Moving {} -> {}...", src.display(), dst.display()).into(),
    );

    let ui_done = ui.as_weak();
    let db_path_thread = db_path.to_path_buf();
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
}

fn spawn_restore_and_whitelist(ui: &AppWindow, db_path: &Path, path_str: String) {
    let root_str = ui.get_symlinks_root_path().to_string();
    ui.set_symlinks_is_busy(true);
    ui.set_symlinks_status_banner(format!("Restoring {path_str} and adding to whitelist...").into());

    let ui_done = ui.as_weak();
    let db_path_thread = db_path.to_path_buf();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<Option<i64>, String> {
            let db = Db::open(&db_path_thread).map_err(|e| e.to_string())?;
            engine::restore_and_whitelist(&db, Path::new(&path_str), "Restored & whitelisted from UI")
                .map_err(|e| e.to_string())
        })();

        let rescanned = if !root_str.is_empty() {
            scan_folders_with_status(&db_path_thread, Path::new(&root_str)).ok()
        } else {
            None
        };

        let _ = ui_done.upgrade_in_event_loop(move |ui| {
            ui.set_symlinks_is_busy(false);
            match outcome {
                Ok(Some(tx_id)) => {
                    ui.set_symlinks_status_banner(
                        format!("Restored folder (tx #{tx_id}) and whitelisted: {path_str}").into(),
                    );
                }
                Ok(None) => {
                    ui.set_symlinks_status_banner(
                        format!("Restored junction target and whitelisted: {path_str}").into(),
                    );
                }
                Err(err) => {
                    ui.set_symlinks_status_banner(
                        format!("Restore & Whitelist failed: {err}").into(),
                    );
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
}

fn update_symlink_whitelist_row(ui: &AppWindow, db: &Db, path_str: &str, new_wl: bool) {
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
    refresh_overview(ui, db);
}

fn spawn_undo(ui: &AppWindow, db_path: &Path, tx_id: Option<i64>) {
    let root_str = ui.get_symlinks_root_path().to_string();
    ui.set_symlinks_is_busy(true);
    let pending_msg = match tx_id {
        Some(id) => format!("Rolling back transaction #{id}..."),
        None => "Rolling back last transaction...".to_string(),
    };
    ui.set_overview_status_message(pending_msg.into());

    let ui_done = ui.as_weak();
    let db_path_thread = db_path.to_path_buf();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<String, String> {
            let db = Db::open(&db_path_thread).map_err(|e| e.to_string())?;
            match tx_id {
                Some(id) => {
                    engine::undo_tx(&db, id).map_err(|e| e.to_string())?;
                    Ok(format!("Transaction #{id} rolled back successfully."))
                }
                None => {
                    engine::undo_last_tx(&db).map_err(|e| e.to_string())?;
                    Ok("Last transaction rolled back successfully.".to_string())
                }
            }
        })();

        let rescanned = if !root_str.is_empty() {
            scan_folders_with_status(&db_path_thread, Path::new(&root_str)).ok()
        } else {
            None
        };

        let _ = ui_done.upgrade_in_event_loop(move |ui| {
            ui.set_symlinks_is_busy(false);
            match outcome {
                Ok(msg) => ui.set_overview_status_message(msg.into()),
                Err(err) => ui.set_overview_status_message(format!("Undo failed: {err}").into()),
            }
            if let Some(items) = rescanned {
                ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(items))));
            }
            if let Ok(db) = Db::open(&db_path_thread) {
                refresh_overview(&ui, &db);
            }
        });
    });
}

pub(crate) fn sync_system_accent(ui: &AppWindow) {
    let theme = ui.global::<Theme>();
    if let Some((r, g, b)) = crate::win11::get_system_accent_rgb() {
        theme.set_system_accent(slint::Color::from_rgb_u8(r, g, b));
        theme.set_has_system_accent(true);
    } else {
        theme.set_has_system_accent(false);
    }
    let idx = ui.get_settings_theme_index();
    theme.set_use_system_accent(idx == 0 && theme.get_has_system_accent());
}

pub(crate) fn sync_dwm_theme(ui: &AppWindow) {
    sync_system_accent(ui);
    let is_dark = ui.global::<Theme>().get_is_dark();
    ui.window().with_winit_window(|winit_win| {
        if let Ok(handle) = winit_win.window_handle() {
            if let raw_window_handle::RawWindowHandle::Win32(win32) = handle.as_raw() {
                let hwnd = win32.hwnd.get() as windows_sys::Win32::Foundation::HWND;
                let dark_val: windows_sys::Win32::Foundation::BOOL = if is_dark { 1 } else { 0 };
                unsafe {
                    windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                        hwnd,
                        windows_sys::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                        &dark_val as *const _ as *const std::ffi::c_void,
                        std::mem::size_of::<windows_sys::Win32::Foundation::BOOL>() as u32,
                    );
                }
            }
        }
    });
}

pub(crate) fn resolve_db_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.is_empty() {
            return PathBuf::from(local).join("Symling").join("symling.db");
        }
    }
    PathBuf::from("symling.db")
}

pub(crate) fn scan_folders_with_status(db_path: &Path, root: &Path) -> Result<Vec<SymlinkFolderItem>, String> {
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

pub(crate) fn refresh_overview(ui: &AppWindow, db: &Db) {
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

pub(crate) fn summarize_tx(db: &Db, tx_id: i64) -> String {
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

pub(crate) fn format_bytes(bytes: u64) -> String {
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

pub(crate) fn format_unix_ts(ts: i64) -> String {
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

