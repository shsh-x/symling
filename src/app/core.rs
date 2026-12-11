use super::backup::bind_backup_callbacks;
use super::confirm::ConfirmState;
use super::history::{bind_history_callbacks, refresh_history};
use super::installer::{bind_installer_callbacks, set_installer_watch_paths_model};
use super::picker::pick_folder_native as pick_folder_with_title;
use super::watchers::{bind_watcher_callbacks, refresh_watchers, sync_watcher};
use crate::db::{ui_action_kind, Db};
use crate::engine;
use crate::engine::history::encode_meta;
use crate::fs;
use crate::installer;
use crate::watcher::{DebouncedWatcher, SuppressionSet};
use crate::{AppWindow, DriveSourceDot, SymlinkFolderItem, SymlinkRootItem, Theme};
use raw_window_handle::HasWindowHandle;
use slint::winit_030::WinitWindowAccessor;
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

pub(crate) fn setup_live_mode(ui: &AppWindow, default_target_base: String) {
    let db_path = resolve_db_path();
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    ui.set_symlinks_is_demo(false);
    ui.set_settings_db_path(db_path.to_string_lossy().into_owned().into());
    ui.set_settings_app_version(env!("CARGO_PKG_VERSION").into());

    let mut auto_start_watchers = true;
    let mut auto_scan_mode = 0i32;

    if let Ok(db) = Db::open(&db_path) {
        refresh_symlinks_roots(ui, &db);
        refresh_custom_links(ui, &db);
        refresh_watchers(ui, &db);
        refresh_history(ui, &db);
        refresh_disks_summary(ui, &db);
        ui.set_settings_default_target_dir(default_target_base.clone().into());
        refresh_settings_from_db(ui, &db);
        auto_start_watchers = ui.get_settings_auto_start_watchers();
        auto_scan_mode = ui.get_settings_auto_scan_mode_index();
    } else {
        ui.set_settings_default_target_dir(default_target_base.clone().into());
        ui.set_global_rules_dialog_new_target_dir(format!("{default_target_base}\\Sorted").into());
        sync_system_accent(ui);
        ui.invoke_apply_theme(0);
    }

    let confirm = ConfirmState::default();
    confirm.bind(ui);

    let suppression = SuppressionSet::default();
    let active_watcher: Arc<Mutex<Option<DebouncedWatcher>>> = Arc::new(Mutex::new(None));
    if auto_start_watchers {
        if let Err(err) = sync_watcher(&db_path, &active_watcher, &suppression, ui.as_weak()) {
            ui.set_watchers_status_message(format!("Watcher startup warning: {err}").into());
        }
    }

    bind_settings_callbacks(ui, &db_path, Arc::clone(&active_watcher), suppression.clone());
    bind_backup_callbacks(ui, db_path.clone(), Arc::clone(&active_watcher), suppression.clone());
    bind_symlinks_callbacks(ui, &db_path, confirm.clone());
    bind_watcher_callbacks(ui, db_path.clone(), active_watcher.clone(), suppression.clone(), confirm.clone());
    bind_history_callbacks(ui, db_path.clone(), active_watcher, suppression, confirm);
    bind_installer_callbacks(ui, db_path);

    if auto_scan_mode == 1 {
        ui.invoke_scan_symlinks_requested();
    }
}

fn parse_bool_setting(val: &str, default: bool) -> bool {
    let lower = val.trim().to_ascii_lowercase();
    if default {
        !matches!(lower.as_str(), "false" | "0" | "no")
    } else {
        matches!(lower.as_str(), "true" | "1" | "yes")
    }
}

pub(crate) fn refresh_settings_from_db(ui: &AppWindow, db: &Db) {
    let mut effective_target_base = ui.get_settings_default_target_dir().to_string();
    if let Ok(Some(saved)) = db.get_setting("default_target_dir") {
        let trimmed = saved.trim();
        if !trimmed.is_empty() {
            effective_target_base = trimmed.to_string();
        }
    }
    let auto_start_watchers = db
        .get_setting("auto_start_watchers")
        .ok()
        .flatten()
        .map(|v| parse_bool_setting(&v, true))
        .unwrap_or(true);
    let confirm_destructive = db
        .get_setting("confirm_destructive_actions")
        .ok()
        .flatten()
        .map(|v| parse_bool_setting(&v, true))
        .unwrap_or(true);
    let stop_installer_exit = db
        .get_setting("stop_installer_watch_on_exit")
        .ok()
        .flatten()
        .map(|v| parse_bool_setting(&v, true))
        .unwrap_or(true);
    let advanced_mode = db
        .get_setting("advanced_mode")
        .ok()
        .flatten()
        .map(|v| parse_bool_setting(&v, false))
        .unwrap_or(false);
    let launch_on_startup = db
        .get_setting("launch_on_startup")
        .ok()
        .flatten()
        .map(|v| parse_bool_setting(&v, false))
        .unwrap_or(false);
    let start_minimized = launch_on_startup
        && db
            .get_setting("start_minimized")
            .ok()
            .flatten()
            .map(|v| parse_bool_setting(&v, false))
            .unwrap_or(false);
    let collapse_small_roots = db
        .get_setting("collapse_small_roots")
        .ok()
        .flatten()
        .map(|v| parse_bool_setting(&v, false))
        .unwrap_or(false);
    let theme_index = db
        .get_setting("app_theme")
        .ok()
        .flatten()
        .map(|v| match v.trim().to_ascii_lowercase().as_str() {
            "light" => 1,
            "dark" => 2,
            _ => 0,
        })
        .unwrap_or(0);
    let auto_scan_mode_index = db
        .get_setting("auto_scan_mode")
        .ok()
        .flatten()
        .map(|v| match v.trim().to_ascii_lowercase().as_str() {
            "on_launch" => 1,
            "periodic" => 2,
            _ => 0,
        })
        .unwrap_or(0);
    let auto_scan_interval_index = db
        .get_setting("auto_scan_interval_mins")
        .ok()
        .flatten()
        .map(|v| match v.trim() {
            "15" => 0,
            "60" => 2,
            "360" => 3,
            _ => 1,
        })
        .unwrap_or(1);
    let default_watcher_mode_index = db
        .get_setting("default_watcher_mode")
        .ok()
        .flatten()
        .map(|v| match v.trim().to_ascii_lowercase().as_str() {
            "auto" | "1" => 1,
            _ => 0,
        })
        .unwrap_or(0);

    let install_roots = installer::load_install_watch_roots(db);
    let install_root_strs: Vec<SharedString> = install_roots
        .iter()
        .map(|p| SharedString::from(p.to_string_lossy().into_owned()))
        .collect();
    ui.set_settings_installer_watch_roots(ModelRc::from(Rc::new(VecModel::from(
        install_root_strs,
    ))));
    set_installer_watch_paths_model(ui, &install_roots);

    ui.set_settings_default_target_dir(effective_target_base.clone().into());
    ui.set_settings_auto_start_watchers(auto_start_watchers);
    ui.set_settings_auto_scan_mode_index(auto_scan_mode_index);
    ui.set_settings_auto_scan_interval_index(auto_scan_interval_index);
    ui.set_settings_confirm_destructive_actions(confirm_destructive);
    ui.set_settings_stop_installer_watch_on_exit(stop_installer_exit);
    ui.set_settings_default_watcher_mode_index(default_watcher_mode_index);
    ui.set_settings_advanced_mode(advanced_mode);
    ui.set_settings_launch_on_startup(launch_on_startup);
    ui.set_settings_start_minimized(start_minimized);
    ui.set_settings_collapse_small_roots(collapse_small_roots);
    ui.set_settings_theme_index(theme_index);
    sync_system_accent(ui);
    ui.invoke_apply_theme(theme_index);
    ui.set_global_rules_dialog_new_target_dir(format!("{effective_target_base}\\Sorted").into());
}

fn bind_settings_callbacks(
    ui: &AppWindow,
    db_path: &Path,
    active_watcher: Arc<Mutex<Option<DebouncedWatcher>>>,
    suppression: SuppressionSet,
) {
    let ui_weak = ui.as_weak();
    let db_path_settings = db_path.to_path_buf();
    ui.on_save_default_target_dir(move |dir| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = dir.trim().to_string();
        if trimmed.is_empty() {
            ui.set_settings_status_message("Enter a valid target directory.".into());
            return;
        }
        match Db::open(&db_path_settings).and_then(|db| db.set_setting("default_target_dir", &trimmed))
        {
            Ok(()) => {
                ui.set_settings_default_target_dir(trimmed.clone().into());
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
    let db_path_adv = db_path.to_path_buf();
    ui.on_toggle_advanced_mode(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = if enabled { "true" } else { "false" };
        if let Err(err) =
            Db::open(&db_path_adv).and_then(|db| db.set_setting("advanced_mode", val))
        {
            ui.set_settings_status_message(format!("Failed to save setting: {err}").into());
        } else {
            ui.set_settings_status_message(
                if enabled {
                    "Advanced mode enabled."
                } else {
                    "Advanced mode disabled."
                }
                .into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    let db_path_auto_watch = db_path.to_path_buf();
    let watcher_ref_setting = active_watcher;
    let sup_ref_setting = suppression;
    ui.on_toggle_auto_start_watchers(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = if enabled { "true" } else { "false" };
        if let Err(err) =
            Db::open(&db_path_auto_watch).and_then(|db| db.set_setting("auto_start_watchers", val))
        {
            ui.set_settings_status_message(format!("Failed to save setting: {err}").into());
            return;
        }
        if enabled {
            if let Err(err) =
                sync_watcher(&db_path_auto_watch, &watcher_ref_setting, &sup_ref_setting, ui.as_weak())
            {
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
    let db_path_confirm = db_path.to_path_buf();
    ui.on_toggle_confirm_destructive_actions(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = if enabled { "true" } else { "false" };
        if let Err(err) = Db::open(&db_path_confirm)
            .and_then(|db| db.set_setting("confirm_destructive_actions", val))
        {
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
    let db_path_theme = db_path.to_path_buf();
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
    ui.on_browse_default_target_dir(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if let Some(picked) = pick_folder_with_title("Select Default Storage Root") {
            ui.set_settings_default_target_dir(picked.into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_add_installer_watch_root(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(picked) = pick_folder_with_title("Select Installer Watched Root") else {
            return;
        };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_settings_status_message("Failed to open database.".into());
            return;
        };
        let mut roots = installer::load_install_watch_roots(&db);
        let picked_path = PathBuf::from(&picked);
        if !roots
            .iter()
            .any(|r| r.to_string_lossy().eq_ignore_ascii_case(&picked))
        {
            roots.push(picked_path);
            if let Err(err) = installer::save_install_watch_roots(&db, &roots) {
                ui.set_settings_status_message(format!("Failed to save paths: {err}").into());
                return;
            }
        }
        refresh_settings_from_db(&ui, &db);
        ui.set_settings_status_message(format!("Added installer watched root: {picked}").into());
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_remove_installer_watch_root(move |path_str| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_settings_status_message("Failed to open database.".into());
            return;
        };
        let mut roots = installer::load_install_watch_roots(&db);
        roots.retain(|r| !r.to_string_lossy().eq_ignore_ascii_case(path_str.as_str()));
        if let Err(err) = installer::save_install_watch_roots(&db, &roots) {
            ui.set_settings_status_message(format!("Failed to remove path: {err}").into());
            return;
        }
        refresh_settings_from_db(&ui, &db);
        ui.set_settings_status_message(format!("Removed installer watched root: {path_str}").into());
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_reset_installer_watch_roots(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Ok(db) = Db::open(&db_p) else {
            ui.set_settings_status_message("Failed to open database.".into());
            return;
        };
        let defaults = installer::default_install_watch_roots();
        if let Err(err) = installer::save_install_watch_roots(&db, &defaults) {
            ui.set_settings_status_message(format!("Failed to reset paths: {err}").into());
            return;
        }
        refresh_settings_from_db(&ui, &db);
        ui.set_settings_status_message("Reset installer watched roots to defaults.".into());
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_toggle_launch_on_startup(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = if enabled { "true" } else { "false" };
        if let Ok(db) = Db::open(&db_p) {
            let _ = db.set_setting("launch_on_startup", val);
            if !enabled {
                let _ = db.set_setting("start_minimized", "false");
                ui.set_settings_start_minimized(false);
            }
        }
        ui.set_settings_status_message(
            if enabled {
                "Launch on startup enabled."
            } else {
                "Launch on startup disabled."
            }
            .into(),
        );
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_toggle_start_minimized(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = if enabled { "true" } else { "false" };
        if let Ok(db) = Db::open(&db_p) {
            let _ = db.set_setting("start_minimized", val);
        }
        ui.set_settings_status_message(
            if enabled {
                "Start minimized enabled."
            } else {
                "Start minimized disabled."
            }
            .into(),
        );
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_auto_scan_changed(move |mode_idx, interval_idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mode_str = match mode_idx {
            1 => "on_launch",
            2 => "periodic",
            _ => "manual",
        };
        let mins_str = match interval_idx {
            0 => "15",
            2 => "60",
            3 => "360",
            _ => "30",
        };
        if let Ok(db) = Db::open(&db_p) {
            let _ = db.set_setting("auto_scan_mode", mode_str);
            let _ = db.set_setting("auto_scan_interval_mins", mins_str);
        }
        ui.set_settings_status_message(format!("Auto-scan updated ({mode_str}).").into());
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_toggle_collapse_small_roots(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = if enabled { "true" } else { "false" };
        if let Ok(db) = Db::open(&db_p) {
            let _ = db.set_setting("collapse_small_roots", val);
        }
        ui.set_settings_status_message(
            if enabled {
                "Small roots (< 5 folders) can now be collapsed."
            } else {
                "Small roots (< 5 folders) stay expanded."
            }
            .into(),
        );
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_toggle_stop_installer_watch_on_exit(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = if enabled { "true" } else { "false" };
        if let Ok(db) = Db::open(&db_p) {
            let _ = db.set_setting("stop_installer_watch_on_exit", val);
        }
        ui.set_settings_status_message(
            if enabled {
                "Installer watch will stop automatically on process exit."
            } else {
                "Installer watch will wait for manual Finish & Review."
            }
            .into(),
        );
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_default_watcher_mode_changed(move |idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = if idx == 1 { "auto" } else { "manual" };
        if let Ok(db) = Db::open(&db_p) {
            let _ = db.set_setting("default_watcher_mode", val);
        }
        ui.set_settings_status_message(format!("Default watcher mode set to {val}.").into());
    });
}

fn bind_symlinks_callbacks(ui: &AppWindow, db_path: &Path, confirm: ConfirmState) {
    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_toggle_symlink_root_expanded(move |root_id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_symlinks_roots();
        let mut updated = Vec::with_capacity(model.row_count());
        let mut scan_path: Option<String> = None;

        for i in 0..model.row_count() {
            if let Some(mut r) = model.row_data(i) {
                if r.id == root_id {
                    r.expanded = !r.expanded;
                    if r.expanded && !has_folders_for_root(&ui, r.path.as_str()) {
                        scan_path = Some(r.path.to_string());
                    }
                }
                updated.push(r);
            }
        }
        ui.set_symlinks_roots(ModelRc::from(Rc::new(VecModel::from(updated))));
        if let Some(path) = scan_path {
            spawn_scan_root(&ui, &db_p, path);
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_scan_symlinks_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let roots = ui.get_symlinks_roots();
        let paths: Vec<String> = (0..roots.row_count())
            .filter_map(|i| roots.row_data(i))
            .filter(|r| !r.is_scanning)
            .map(|r| r.path.to_string())
            .collect();
        if paths.is_empty() {
            ui.set_symlinks_status_banner("No watched roots configured.".into());
            return;
        }
        for path in paths {
            spawn_scan_root(&ui, &db_p, path);
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_open_move_dialog_requested(move |src_path, is_custom_link| {
        let Some(ui) = ui_weak.upgrade() else { return };
        open_move_dialog(&ui, src_path.as_str(), is_custom_link);
    });

    let ui_weak = ui.as_weak();
    ui.on_move_dialog_create_subfolder(move |folder_name| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = folder_name.trim().to_string();
        if trimmed.is_empty() || trimmed.contains('\\') || trimmed.contains('/') || trimmed == ".." {
            ui.set_move_dialog_error("Enter a valid subfolder name.".into());
            return;
        }
        let store_root = ui.get_move_dialog_store_root().to_string();
        if store_root.trim().is_empty() {
            ui.set_move_dialog_error("Configure a storage root in Settings first.".into());
            return;
        }
        let new_dir = Path::new(&store_root).join(&trimmed);
        if let Err(err) = std::fs::create_dir_all(&new_dir) {
            ui.set_move_dialog_error(format!("Failed to create folder: {err}").into());
            return;
        }
        let subs = list_store_subfolders(Path::new(&store_root));
        ui.set_move_dialog_subfolders(ModelRc::from(Rc::new(VecModel::from(subs))));
        ui.set_move_dialog_selected_subfolder(trimmed.into());
        ui.set_move_dialog_creating_folder(false);
        ui.set_move_dialog_new_folder_name("".into());
        ui.set_move_dialog_error("".into());
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    let confirm_move = confirm.clone();
    ui.on_move_and_link_confirmed(move |src_path, target_base, target_name, is_custom_link| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let base_str = target_base.trim().to_string();
        let name_str = target_name.trim().to_string();
        if base_str.is_empty() || name_str.is_empty() {
            ui.set_move_dialog_error("Specify a valid destination and folder name.".into());
            return;
        }
        ui.set_move_dialog_open(false);
        let src = PathBuf::from(src_path.as_str());
        let dst = Path::new(&base_str).join(&name_str);
        let detail = format!("{}\n-> {}", src.display(), dst.display());
        let db_run = db_p.clone();
        confirm_move.confirm_or_run(
            &ui,
            "Move & Link Folder",
            "Move this folder to the target store and replace it with an NTFS Junction?",
            &detail,
            "Move & Link",
            move |ui| {
                spawn_move_and_link(ui, &db_run, src, dst, is_custom_link);
            },
        );
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    let confirm_wl = confirm;
    ui.on_toggle_whitelist_requested(move |folder_path, currently_wl| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let path_str = folder_path.to_string();
        let Ok(db) = Db::open(&db_p) else {
            ui.set_symlinks_status_banner("Failed to open database.".into());
            return;
        };

        if currently_wl {
            let prev_entry = db
                .list_whitelist()
                .ok()
                .and_then(|list| list.into_iter().find(|w| w.path.eq_ignore_ascii_case(&path_str)));
            if let Err(err) = db.remove_whitelist(&path_str) {
                ui.set_symlinks_status_banner(format!("Whitelist update failed: {err}").into());
                return;
            }
            if let Some(entry) = prev_entry {
                let meta = encode_meta(&[
                    ("recursive", if entry.recursive { "1" } else { "0" }),
                    ("reason", &entry.reason),
                ]);
                let _ = db.record_ui_history(
                    ui_action_kind::REMOVE_WHITELIST,
                    &format!("Removed from whitelist: {path_str}"),
                    &path_str,
                    &meta,
                );
                refresh_history(&ui, &db);
            }
            update_symlink_whitelist_row(&ui, &path_str, false);
            super::installer::sync_installer_detected_item(&ui, &db, &path_str);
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
            let db_restore = db_p.clone();
            let path_restore = path_str.clone();
            let db_only = db_p.clone();
            let path_only = path_str.clone();
            confirm_wl.ask_choice(
                &ui,
                "Folder is Already Linked",
                "This folder is currently an NTFS Junction. Restore the folder back to its original location before whitelisting, or whitelist the link as-is?",
                &detail,
                "Restore & Whitelist",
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
                        let meta = encode_meta(&[("recursive", "1"), ("reason", "Whitelisted from UI")]);
                        let _ = db.record_ui_history(
                            ui_action_kind::ADD_WHITELIST,
                            &format!("Whitelisted: {path_only}"),
                            &path_only,
                            &meta,
                        );
                        refresh_history(ui, &db);
                        update_symlink_whitelist_row(ui, &path_only, true);
                        super::installer::sync_installer_detected_item(ui, &db, &path_only);
                    }
                },
            );
            return;
        }

        if let Err(err) = db.add_whitelist(&path_str, true, "Whitelisted from UI") {
            ui.set_symlinks_status_banner(format!("Whitelist update failed: {err}").into());
            return;
        }
        let meta = encode_meta(&[("recursive", "1"), ("reason", "Whitelisted from UI")]);
        let _ = db.record_ui_history(
            ui_action_kind::ADD_WHITELIST,
            &format!("Whitelisted: {path_str}"),
            &path_str,
            &meta,
        );
        refresh_history(&ui, &db);
        update_symlink_whitelist_row(&ui, &path_str, true);
        super::installer::sync_installer_detected_item(&ui, &db, &path_str);
    });

    let ui_weak = ui.as_weak();
    ui.on_reveal_in_explorer_requested(move |path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let path_str = path.trim();
        if path_str.is_empty() {
            return;
        }
        if let Err(err) = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{path_str}"))
            .spawn()
        {
            ui.set_symlinks_status_banner(format!("Failed to open Explorer: {err}").into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_add_custom_link_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let ui_done = ui.as_weak();
        let db_thread = db_p.clone();
        std::thread::spawn(move || {
            let picked = pick_folder_native();
            let _ = ui_done.upgrade_in_event_loop(move |ui| {
                let Some(folder_path) = picked else { return };
                let p = Path::new(&folder_path);
                if let Ok(Some(target)) = fs::read_junction_target(p) {
                    if let Ok(db) = Db::open(&db_thread) {
                        let target_str = target.to_string_lossy().into_owned();
                        if let Err(err) = db.add_custom_redirect(&folder_path, &target_str) {
                            ui.set_symlinks_status_banner(
                                format!("Failed to save custom link: {err}").into(),
                            );
                        } else {
                            let meta = encode_meta(&[("dst_path", &target_str)]);
                            let _ = db.record_ui_history(
                                ui_action_kind::ADD_CUSTOM_LINK,
                                &format!("Added Custom Link: {folder_path} -> {target_str}"),
                                &folder_path,
                                &meta,
                            );
                            refresh_custom_links(&ui, &db);
                            refresh_history(&ui, &db);
                            refresh_disks_summary(&ui, &db);
                            ui.set_symlinks_status_banner(
                                format!("Added Custom Link: {folder_path} -> {target_str}").into(),
                            );
                        }
                    }
                } else {
                    open_move_dialog(&ui, &folder_path, true);
                }
            });
        });
    });
}

fn open_move_dialog(ui: &AppWindow, src_path: &str, is_custom_link: bool) {
    let store_root = ui.get_settings_default_target_dir().to_string();
    let src_name = Path::new(src_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let subs = if store_root.trim().is_empty() {
        Vec::new()
    } else {
        list_store_subfolders(Path::new(&store_root))
    };

    ui.set_move_dialog_src_path(src_path.into());
    ui.set_move_dialog_src_name(src_name.clone().into());
    ui.set_move_dialog_store_root(store_root.into());
    ui.set_move_dialog_subfolders(ModelRc::from(Rc::new(VecModel::from(subs))));
    ui.set_move_dialog_selected_subfolder("".into());
    ui.set_move_dialog_rename_enabled(false);
    ui.set_move_dialog_custom_name(src_name.into());
    ui.set_move_dialog_creating_folder(false);
    ui.set_move_dialog_new_folder_name("".into());
    ui.set_move_dialog_error("".into());
    ui.set_move_dialog_is_custom_link(is_custom_link);
    ui.set_move_dialog_open(true);
}

fn list_store_subfolders(store_root: &Path) -> Vec<SharedString> {
    let Ok(entries) = std::fs::read_dir(store_root) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().map(|ft| ft.is_dir()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort_by_key(|a| a.to_ascii_lowercase());
    names.into_iter().map(SharedString::from).collect()
}

fn pick_folder_native() -> Option<String> {
    super::picker::pick_folder_native("Select a folder to link or track")
}

fn has_folders_for_root(ui: &AppWindow, root_path: &str) -> bool {
    let model = ui.get_symlinks_folders();
    (0..model.row_count())
        .filter_map(|i| model.row_data(i))
        .any(|f| f.root_path.as_str().eq_ignore_ascii_case(root_path))
}

fn set_root_scanning(ui: &AppWindow, root_path: &str, scanning: bool) {
    let model = ui.get_symlinks_roots();
    let mut updated = Vec::with_capacity(model.row_count());
    for i in 0..model.row_count() {
        if let Some(mut r) = model.row_data(i) {
            if r.path.as_str().eq_ignore_ascii_case(root_path) {
                r.is_scanning = scanning;
                if scanning {
                    r.expanded = true;
                }
            }
            updated.push(r);
        }
    }
    ui.set_symlinks_roots(ModelRc::from(Rc::new(VecModel::from(updated))));
}

fn merge_root_scan_results(ui: &AppWindow, root_path: &str, new_items: Vec<SymlinkFolderItem>) {
    let linked_count = new_items.iter().filter(|i| i.is_linked).count() as i32;
    let whitelisted_count = new_items.iter().filter(|i| i.is_whitelisted).count() as i32;
    let folder_count = new_items.len() as i32;

    let model = ui.get_symlinks_folders();
    let mut merged: Vec<SymlinkFolderItem> = (0..model.row_count())
        .filter_map(|i| model.row_data(i))
        .filter(|f| !f.root_path.as_str().eq_ignore_ascii_case(root_path))
        .collect();
    merged.extend(new_items);
    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(merged))));

    let roots_model = ui.get_symlinks_roots();
    let mut updated_roots = Vec::with_capacity(roots_model.row_count());
    for i in 0..roots_model.row_count() {
        if let Some(mut r) = roots_model.row_data(i) {
            if r.path.as_str().eq_ignore_ascii_case(root_path) {
                r.is_scanning = false;
                r.folder_count = folder_count;
                r.linked_count = linked_count;
                r.whitelisted_count = whitelisted_count;
            }
            updated_roots.push(r);
        }
    }
    ui.set_symlinks_roots(ModelRc::from(Rc::new(VecModel::from(updated_roots))));
}

fn spawn_scan_root(ui: &AppWindow, db_path: &Path, root_path: String) {
    set_root_scanning(ui, &root_path, true);
    let ui_done = ui.as_weak();
    let db_thread = db_path.to_path_buf();
    std::thread::spawn(move || {
        let result = scan_folders_with_status(&db_thread, Path::new(&root_path));
        let _ = ui_done.upgrade_in_event_loop(move |ui| match result {
            Ok(items) => {
                let count = items.len();
                merge_root_scan_results(&ui, &root_path, items);
                ui.set_symlinks_status_banner(
                    format!("Scanned {count} folder(s) in {root_path}.").into(),
                );
            }
            Err(err) => {
                set_root_scanning(&ui, &root_path, false);
                ui.set_symlinks_status_banner(format!("Scan failed: {err}").into());
            }
        });
    });
}

fn find_matching_root_for_path(ui: &AppWindow, folder_path: &Path) -> Option<String> {
    let parent = folder_path.parent()?.to_string_lossy().into_owned();
    let roots = ui.get_symlinks_roots();
    (0..roots.row_count())
        .filter_map(|i| roots.row_data(i))
        .find(|r| r.path.as_str().eq_ignore_ascii_case(&parent))
        .map(|r| r.path.to_string())
}

fn spawn_move_and_link(
    ui: &AppWindow,
    db_path: &Path,
    src: PathBuf,
    dst: PathBuf,
    is_custom_link: bool,
) {
    let matching_root = find_matching_root_for_path(ui, &src);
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
            let tx_id = engine::execute_move_and_link(&db, &src, &dst).map_err(|e| e.to_string())?;
            if is_custom_link {
                let src_s = src.to_string_lossy().into_owned();
                let dst_s = dst.to_string_lossy().into_owned();
                let _ = db.add_custom_redirect(&src_s, &dst_s);
                let meta = encode_meta(&[("dst_path", &dst_s)]);
                let _ = db.record_ui_history(
                    ui_action_kind::ADD_CUSTOM_LINK,
                    &format!("Added Custom Link: {src_s} -> {dst_s}"),
                    &src_s,
                    &meta,
                );
            }
            Ok(tx_id)
        })();

        let rescanned = matching_root.as_ref().and_then(|r| {
            scan_folders_with_status(&db_path_thread, Path::new(r)).ok()
        });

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
            if let (Some(root_p), Some(items)) = (matching_root, rescanned) {
                merge_root_scan_results(&ui, &root_p, items);
            }
            if let Ok(db) = Db::open(&db_path_thread) {
                refresh_custom_links(&ui, &db);
                refresh_history(&ui, &db);
                refresh_disks_summary(&ui, &db);
                super::installer::sync_installer_detected_item(&ui, &db, &src.to_string_lossy());
            }
        });
    });
}

fn spawn_restore_and_whitelist(ui: &AppWindow, db_path: &Path, path_str: String) {
    let matching_root = find_matching_root_for_path(ui, Path::new(&path_str));
    ui.set_symlinks_is_busy(true);
    ui.set_symlinks_status_banner(format!("Restoring {path_str} and adding to whitelist...").into());

    let ui_done = ui.as_weak();
    let db_path_thread = db_path.to_path_buf();
    std::thread::spawn(move || {
        let outcome = (|| -> Result<Option<i64>, String> {
            let db = Db::open(&db_path_thread).map_err(|e| e.to_string())?;
            let res = engine::restore_and_whitelist(
                &db,
                Path::new(&path_str),
                "Restored & whitelisted from UI",
            )
            .map_err(|e| e.to_string())?;
            let _ = db.remove_custom_redirect(&path_str);
            let wl_meta = encode_meta(&[
                ("recursive", "1"),
                ("reason", "Restored & whitelisted from UI"),
            ]);
            let _ = db.record_ui_history(
                ui_action_kind::ADD_WHITELIST,
                &format!("Whitelisted: {path_str}"),
                &path_str,
                &wl_meta,
            );
            Ok(res)
        })();

        let rescanned = matching_root.as_ref().and_then(|r| {
            scan_folders_with_status(&db_path_thread, Path::new(r)).ok()
        });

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
            if let (Some(root_p), Some(items)) = (matching_root, rescanned) {
                merge_root_scan_results(&ui, &root_p, items);
            }
            if let Ok(db) = Db::open(&db_path_thread) {
                refresh_custom_links(&ui, &db);
                refresh_history(&ui, &db);
                refresh_disks_summary(&ui, &db);
                super::installer::sync_installer_detected_item(&ui, &db, &path_str);
            }
        });
    });
}

fn update_whitelist_items(
    items: impl Iterator<Item = SymlinkFolderItem>,
    path_str: &str,
    new_wl: bool,
) -> Vec<SymlinkFolderItem> {
    items
        .map(|mut item| {
            if item.path.as_str().eq_ignore_ascii_case(path_str) {
                item.is_whitelisted = new_wl;
                if new_wl {
                    item.status_kind = "whitelisted".into();
                    item.status_text = "Whitelisted".into();
                } else if item.is_linked {
                    item.status_kind = "linked".into();
                    item.status_text = "Linked".into();
                } else if !item.is_locked {
                    item.status_kind = "normal".into();
                    item.status_text = "Normal".into();
                }
            }
            item
        })
        .collect()
}

fn update_symlink_whitelist_row(ui: &AppWindow, path_str: &str, new_wl: bool) {
    let model = ui.get_symlinks_folders();
    let updated = update_whitelist_items(
        (0..model.row_count()).filter_map(|i| model.row_data(i)),
        path_str,
        new_wl,
    );
    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(updated))));

    let custom_model = ui.get_symlinks_custom_links();
    let updated_custom = update_whitelist_items(
        (0..custom_model.row_count()).filter_map(|i| custom_model.row_data(i)),
        path_str,
        new_wl,
    );
    ui.set_symlinks_custom_links(ModelRc::from(Rc::new(VecModel::from(updated_custom))));
}

pub(crate) fn refresh_symlinks_roots(ui: &AppWindow, db: &Db) {
    let existing = ui.get_symlinks_roots();
    let mut prev_state: HashMap<i32, SymlinkRootItem> = HashMap::new();
    for i in 0..existing.row_count() {
        if let Some(r) = existing.row_data(i) {
            prev_state.insert(r.id, r);
        }
    }

    let roots = db.list_watch_roots().unwrap_or_default();
    let items: Vec<SymlinkRootItem> = roots
        .into_iter()
        .map(|r| {
            let prev = prev_state.get(&(r.id as i32));
            SymlinkRootItem {
                id: r.id as i32,
                path: r.path.into(),
                expanded: prev.map(|p| p.expanded).unwrap_or(false),
                is_scanning: prev.map(|p| p.is_scanning).unwrap_or(false),
                folder_count: prev.map(|p| p.folder_count).unwrap_or(0),
                linked_count: prev.map(|p| p.linked_count).unwrap_or(0),
                whitelisted_count: prev.map(|p| p.whitelisted_count).unwrap_or(0),
            }
        })
        .collect();
    ui.set_symlinks_roots(ModelRc::from(Rc::new(VecModel::from(items))));
}

pub(crate) fn refresh_custom_links(ui: &AppWindow, db: &Db) {
    let redirects = db.list_custom_redirects().unwrap_or_default();
    let items: Vec<SymlinkFolderItem> = redirects
        .into_iter()
        .map(|cr| {
            let src = Path::new(&cr.src_path);
            let name = src
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| cr.src_path.clone());
            let junction_target = fs::read_junction_target(src).ok().flatten();
            let is_linked = junction_target.is_some();
            let is_whitelisted = db.is_whitelisted(&cr.src_path).unwrap_or(false);
            let target_path = junction_target
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| cr.dst_path.clone());

            let (status_kind, status_text) = if is_linked {
                ("linked", "Linked")
            } else if is_whitelisted {
                ("whitelisted", "Whitelisted")
            } else {
                ("normal", "Normal")
            };

            SymlinkFolderItem {
                root_path: "".into(),
                name: name.into(),
                path: cr.src_path.into(),
                target_path: target_path.into(),
                size_text: "—".into(),
                file_count_text: "Custom Link".into(),
                status_kind: status_kind.into(),
                status_text: status_text.into(),
                is_linked,
                is_whitelisted,
                is_locked: false,
            }
        })
        .collect();
    ui.set_symlinks_custom_links(ModelRc::from(Rc::new(VecModel::from(items))));
}

pub(crate) fn sync_system_accent(ui: &AppWindow) {
    let theme = ui.global::<Theme>();
    if let Some((r, g, b)) = crate::win11::get_system_accent_rgb() {
        theme.set_system_accent(slint::Color::from_rgb_u8(r, g, b));
        let luma = 0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32);
        theme.set_system_accent_is_light(luma > 150.0);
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

pub(crate) fn scan_folders_with_status(
    db_path: &Path,
    root: &Path,
) -> Result<Vec<SymlinkFolderItem>, String> {
    let db = Db::open(db_path).map_err(|e| e.to_string())?;
    let entries = fs::scan_dir(root).map_err(|e| e.to_string())?;
    let root_str = root.to_string_lossy().into_owned();

    let mut items = Vec::with_capacity(entries.len());
    for entry in entries {
        let path_str = entry.path.to_string_lossy().into_owned();
        let is_whitelisted = db.is_whitelisted(&path_str).unwrap_or(false);
        let is_linked = entry.is_reparse_point;
        let target_path = entry
            .target_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        let locks = if !is_linked && !is_whitelisted {
            fs::check_locks(&entry.path).unwrap_or_default()
        } else {
            Vec::new()
        };
        let is_locked = !locks.is_empty();

        let (status_kind, status_text) = if is_linked {
            ("linked", "Linked".to_string())
        } else if is_whitelisted {
            ("whitelisted", "Whitelisted".to_string())
        } else if is_locked {
            ("locked", format!("Locked: {}", locks.join(", ")))
        } else {
            ("normal", "Normal".to_string())
        };

        items.push(SymlinkFolderItem {
            root_path: root_str.clone().into(),
            name: entry.name.into(),
            path: path_str.into(),
            target_path: target_path.into(),
            size_text: format_bytes(entry.size_bytes).into(),
            file_count_text: format!("{} files", entry.file_count).into(),
            status_kind: status_kind.into(),
            status_text: status_text.into(),
            is_linked,
            is_whitelisted,
            is_locked,
        });
    }

    Ok(items)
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

/// Returns a deterministic Fluent-friendly color dot for a Windows drive letter (`C:`, `D:`, etc.).
pub(crate) fn drive_color_for_letter(letter: &str) -> Color {
    const PALETTE: &[(u8, u8, u8)] = &[
        (0x00, 0x78, 0xD4), // C: Fluent Blue
        (0x10, 0x7C, 0x10), // D: Fluent Green
        (0x87, 0x64, 0xB8), // E: Fluent Purple
        (0xCA, 0x50, 0x10), // F: Fluent Orange
        (0x00, 0xB7, 0xC3), // G: Fluent Teal
        (0xE3, 0x00, 0x8C), // H: Fluent Magenta
        (0xFF, 0xB9, 0x00), // I: Fluent Gold
        (0xD1, 0x34, 0x38), // J: Fluent Red
    ];
    let ch = letter
        .trim()
        .chars()
        .next()
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or('C');
    let idx = if ('C'..='Z').contains(&ch) {
        (ch as usize - 'C' as usize) % PALETTE.len()
    } else {
        (ch as usize) % PALETTE.len()
    };
    let (r, g, b) = PALETTE[idx];
    Color::from_rgb_u8(r, g, b)
}

fn extract_drive_letter(path: &str) -> Option<String> {
    let trimmed = path.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        Some(format!("{}:", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

/// Counts active linked folders across `watch_roots` and `custom_redirects` and
/// updates each `DiskInfo` card's `source_dots` with per-source-drive counts.
pub(crate) fn refresh_disks_summary(ui: &AppWindow, db: &Db) {
    // Map: dst_drive -> (src_drive -> count)
    let mut counts: HashMap<String, BTreeMap<String, usize>> = HashMap::new();
    let mut seen_srcs: HashSet<String> = HashSet::new();

    if let Ok(roots) = db.list_watch_roots() {
        for root in roots {
            let Ok(entries) = std::fs::read_dir(&root.path) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) == 0 {
                    continue;
                }
                let src_str = p.to_string_lossy().into_owned();
                let key = src_str.trim_end_matches(['\\', '/']).to_ascii_lowercase();
                if !seen_srcs.insert(key) {
                    continue;
                }
                if let Ok(Some(target)) = fs::read_junction_target(&p) {
                    if let (Some(src_drv), Some(dst_drv)) = (
                        extract_drive_letter(&src_str),
                        extract_drive_letter(&target.to_string_lossy()),
                    ) {
                        *counts
                            .entry(dst_drv)
                            .or_default()
                            .entry(src_drv)
                            .or_insert(0) += 1;
                    }
                }
            }
        }
    }

    if let Ok(redirects) = db.list_custom_redirects() {
        for cr in redirects {
            let key = cr
                .src_path
                .trim_end_matches(['\\', '/'])
                .to_ascii_lowercase();
            if !seen_srcs.insert(key) {
                continue;
            }
            let p = Path::new(&cr.src_path);
            if let Ok(Some(target)) = fs::read_junction_target(p) {
                if let (Some(src_drv), Some(dst_drv)) = (
                    extract_drive_letter(&cr.src_path),
                    extract_drive_letter(&target.to_string_lossy()),
                ) {
                    *counts
                        .entry(dst_drv)
                        .or_default()
                        .entry(src_drv)
                        .or_insert(0) += 1;
                }
            }
        }
    }

    let model = ui.get_disks();
    let mut updated = Vec::with_capacity(model.row_count());
    for i in 0..model.row_count() {
        if let Some(mut d) = model.row_data(i) {
            let dst_key = d.letter.as_str().trim_end_matches('\\').to_ascii_uppercase();
            d.drive_color = drive_color_for_letter(&dst_key);
            let dots: Vec<DriveSourceDot> = counts
                .get(&dst_key)
                .map(|src_map| {
                    src_map
                        .iter()
                        .map(|(src_drv, &count)| {
                            let noun = if count == 1 { "folder" } else { "folders" };
                            DriveSourceDot {
                                color: drive_color_for_letter(src_drv),
                                tooltip: format!("{count} {noun} moved from {src_drv}").into(),
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            d.source_dots = ModelRc::from(Rc::new(VecModel::from(dots)));
            updated.push(d);
        }
    }
    ui.set_disks(ModelRc::from(Rc::new(VecModel::from(updated))));
}
