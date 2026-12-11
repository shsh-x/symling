use super::helpers::{open_db_or, parse_bool_setting, sync_dwm_theme, sync_system_accent};
use super::installer::set_installer_watch_paths_model;
use super::picker::pick_folder_native as pick_folder_with_title;
use super::watchers::sync_watcher;
use crate::db::Db;
use crate::installer;
use crate::watcher::{DebouncedWatcher, SuppressionSet};
use crate::AppWindow;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

pub(crate) fn refresh_settings_from_db(ui: &AppWindow, db: &Db) {
    let mut effective_target_base = ui.get_settings_default_target_dir().to_string();
    if let Ok(Some(saved)) = db.get_setting("default_target_dir") {
        let trimmed = saved.trim();
        if !trimmed.is_empty() {
            effective_target_base = trimmed.to_string();
        }
    }
    let bool_setting = |key: &str, default: bool| {
        db.get_setting(key)
            .ok()
            .flatten()
            .map(|v| parse_bool_setting(&v, default))
            .unwrap_or(default)
    };

    let auto_start_watchers = bool_setting("auto_start_watchers", true);
    let confirm_destructive = bool_setting("confirm_destructive_actions", true);
    let stop_installer_exit = bool_setting("stop_installer_watch_on_exit", true);
    let advanced_mode = bool_setting("advanced_mode", false);
    let launch_on_startup = bool_setting("launch_on_startup", false);
    let start_minimized = launch_on_startup && bool_setting("start_minimized", false);
    let collapse_small_roots = bool_setting("collapse_small_roots", false);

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

fn save_bool_setting(ui: &AppWindow, db_path: &Path, key: &str, enabled: bool, on_msg: &str, off_msg: &str) {
    let val = if enabled { "true" } else { "false" };
    if let Err(err) = Db::open(db_path).and_then(|db| db.set_setting(key, val)) {
        ui.set_settings_status_message(format!("Failed to save setting: {err}").into());
    } else {
        ui.set_settings_status_message(if enabled { on_msg } else { off_msg }.into());
    }
}

pub(crate) fn bind_settings_callbacks(
    ui: &AppWindow,
    db_path: &Path,
    active_watcher: Arc<Mutex<Option<DebouncedWatcher>>>,
    suppression: SuppressionSet,
) {
    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_save_default_target_dir(move |dir| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = dir.trim().to_string();
        if trimmed.is_empty() {
            ui.set_settings_status_message("Enter a valid target directory.".into());
            return;
        }
        match Db::open(&db_p).and_then(|db| db.set_setting("default_target_dir", &trimmed)) {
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
    let db_p = db_path.to_path_buf();
    ui.on_toggle_advanced_mode(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        save_bool_setting(
            &ui,
            &db_p,
            "advanced_mode",
            enabled,
            "Advanced mode enabled.",
            "Advanced mode disabled.",
        );
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_toggle_auto_start_watchers(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = if enabled { "true" } else { "false" };
        if let Err(err) = Db::open(&db_p).and_then(|db| db.set_setting("auto_start_watchers", val)) {
            ui.set_settings_status_message(format!("Failed to save setting: {err}").into());
            return;
        }
        if enabled {
            if let Err(err) = sync_watcher(&db_p, &active_watcher, &suppression, ui.as_weak()) {
                ui.set_settings_status_message(
                    format!("Saved setting, watcher warning: {err}").into(),
                );
            } else {
                ui.set_settings_status_message("Auto-start watchers enabled.".into());
            }
        } else {
            if let Ok(mut guard) = active_watcher.lock() {
                *guard = None;
            }
            ui.set_settings_status_message("Auto-start watchers disabled.".into());
        }
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_toggle_confirm_destructive_actions(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        save_bool_setting(
            &ui,
            &db_p,
            "confirm_destructive_actions",
            enabled,
            "Confirmation prompts enabled for destructive actions.",
            "Confirmation prompts disabled.",
        );
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_theme_changed(move |idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let val = match idx {
            1 => "light",
            2 => "dark",
            _ => "auto",
        };
        if let Err(err) = Db::open(&db_p).and_then(|db| db.set_setting("app_theme", val)) {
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
        let Some(db) = open_db_or(&db_p, |msg| ui.set_settings_status_message(msg.into())) else {
            return;
        };
        let mut roots = installer::load_install_watch_roots(&db);
        if !roots
            .iter()
            .any(|r| r.to_string_lossy().eq_ignore_ascii_case(&picked))
        {
            roots.push(PathBuf::from(&picked));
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
        let Some(db) = open_db_or(&db_p, |msg| ui.set_settings_status_message(msg.into())) else {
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
        let Some(db) = open_db_or(&db_p, |msg| ui.set_settings_status_message(msg.into())) else {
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
        save_bool_setting(
            &ui,
            &db_p,
            "start_minimized",
            enabled,
            "Start minimized enabled.",
            "Start minimized disabled.",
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
        save_bool_setting(
            &ui,
            &db_p,
            "collapse_small_roots",
            enabled,
            "Small roots (< 5 folders) can now be collapsed.",
            "Small roots (< 5 folders) stay expanded.",
        );
    });

    let ui_weak = ui.as_weak();
    let db_p = db_path.to_path_buf();
    ui.on_toggle_stop_installer_watch_on_exit(move |enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        save_bool_setting(
            &ui,
            &db_p,
            "stop_installer_watch_on_exit",
            enabled,
            "Installer watch will stop automatically on process exit.",
            "Installer watch will wait for manual Finish & Review.",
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
