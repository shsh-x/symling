use super::backup::bind_backup_callbacks;
use super::confirm::ConfirmState;
use super::disks::refresh_disks_summary;
use super::helpers::{resolve_db_path, sync_system_accent};
use super::history::{bind_history_callbacks, refresh_history};
use super::installer::bind_installer_callbacks;
use super::settings::{bind_settings_callbacks, refresh_settings_from_db};
use super::symlinks::{bind_symlinks_callbacks, refresh_custom_links, refresh_symlinks_roots};
use super::watchers::{bind_watcher_callbacks, refresh_watchers, sync_watcher};
use super::wizard::{bind_setup_wizard_callbacks, maybe_show_setup_wizard};
use crate::db::Db;
use crate::watcher::{DebouncedWatcher, SuppressionSet};
use crate::AppWindow;
use slint::ComponentHandle;
use std::sync::{Arc, Mutex};

pub(crate) fn setup_live_mode(ui: &AppWindow, default_target_base: String) {
    let db_path = resolve_db_path();
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    crate::logger::init(&db_path);
    crate::logger::info(&format!(
        "App startup (v{}), DB path: {}",
        env!("CARGO_PKG_VERSION"),
        db_path.display()
    ));

    ui.set_symlinks_is_demo(false);
    ui.set_settings_db_path(db_path.to_string_lossy().into_owned().into());
    ui.set_settings_app_version(env!("CARGO_PKG_VERSION").into());

    let mut auto_scan_mode = 0i32;

    if let Ok(db) = Db::open(&db_path) {
        refresh_symlinks_roots(ui, &db);
        refresh_custom_links(ui, &db);
        refresh_watchers(ui, &db);
        refresh_history(ui, &db);
        refresh_disks_summary(ui, &db);
        ui.set_settings_default_target_dir(default_target_base.clone().into());
        refresh_settings_from_db(ui, &db);
        auto_scan_mode = ui.get_settings_auto_scan_mode_index();
        maybe_show_setup_wizard(ui, &db, &default_target_base);
    } else {
        crate::logger::error(&format!("Failed to open DB at {}", db_path.display()));
        ui.set_settings_default_target_dir(default_target_base.clone().into());
        ui.set_global_rules_dialog_new_target_dir(format!("{default_target_base}\\Sorted").into());
        sync_system_accent(ui);
        ui.invoke_apply_theme(0);
    }

    let confirm = ConfirmState::default();
    confirm.bind(ui);

    let suppression = SuppressionSet::default();
    let active_watcher: Arc<Mutex<Option<DebouncedWatcher>>> = Arc::new(Mutex::new(None));
    if let Err(err) = sync_watcher(&db_path, &active_watcher, &suppression, ui.as_weak()) {
        crate::logger::warn(&format!("Watcher startup warning: {err}"));
        ui.set_watchers_status_message(format!("Watcher startup warning: {err}").into());
    }

    bind_settings_callbacks(ui, &db_path);
    bind_backup_callbacks(ui, db_path.clone(), Arc::clone(&active_watcher), suppression.clone());
    bind_symlinks_callbacks(ui, &db_path, confirm.clone());
    bind_watcher_callbacks(
        ui,
        db_path.clone(),
        active_watcher.clone(),
        suppression.clone(),
        confirm.clone(),
    );
    bind_history_callbacks(ui, db_path.clone(), active_watcher, suppression, confirm);
    bind_installer_callbacks(ui, db_path.clone());
    bind_setup_wizard_callbacks(ui, db_path);

    if auto_scan_mode == 1 {
        ui.invoke_scan_symlinks_requested();
    }
}
