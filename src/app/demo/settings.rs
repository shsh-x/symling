use super::super::helpers::sync_dwm_theme;
use crate::{AppWindow, RestoreDriveGroup, RestorePathItem};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::rc::Rc;

fn default_demo_install_roots() -> Vec<SharedString> {
    vec![
        SharedString::from(r"C:\Users\Administrator\AppData\Roaming"),
        SharedString::from(r"C:\Users\Administrator\AppData\Local"),
        SharedString::from(r"C:\Users\Administrator\AppData\LocalLow"),
        SharedString::from(r"C:\Users\Administrator\Documents"),
        SharedString::from(r"C:\ProgramData"),
    ]
}

pub(super) fn setup_demo_settings(ui: &AppWindow) {
    ui.set_settings_default_target_dir("D:\\SymlingStore".into());
    ui.set_settings_db_path("C:\\Users\\Administrator\\AppData\\Local\\Symling\\symling.db".into());
    ui.set_settings_app_version(env!("CARGO_PKG_VERSION").into());
    ui.set_settings_installer_watch_roots(ModelRc::from(Rc::new(VecModel::from(
        default_demo_install_roots(),
    ))));

    let ui_weak = ui.as_weak();
    ui.on_save_default_target_dir(move |dir| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = dir.trim().to_string();
        if trimmed.is_empty() {
            ui.set_settings_status_message("Enter a valid target directory.".into());
            return;
        }
        ui.set_settings_default_target_dir(trimmed.clone().into());
        ui.set_settings_status_message(format!("Saved default target directory: {trimmed}").into());
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_confirm_destructive_actions(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message(
                format!("Confirm destructive actions set to {enabled}.").into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_advanced_mode(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message(format!("Advanced mode set to {enabled}.").into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_show_educational_tooltips(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message(
                format!("Educational tooltips set to {enabled}.").into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_theme_changed(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            sync_dwm_theme(&ui);
            let label = match idx {
                1 => "Light (Blue accent)",
                2 => "Dark (Blue accent)",
                _ => "Auto (System)",
            };
            ui.set_settings_status_message(format!("Theme set to {label}.").into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_launch_on_startup(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            if !enabled {
                ui.set_settings_start_minimized(false);
            }
            ui.set_settings_status_message(format!("Launch on startup set to {enabled}.").into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_start_minimized(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message(format!("Start minimized set to {enabled}.").into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_auto_scan_changed(move |mode_idx, _| {
        if let Some(ui) = ui_weak.upgrade() {
            let label = match mode_idx {
                1 => "On launch",
                2 => "Periodic interval",
                _ => "Manual only",
            };
            ui.set_settings_status_message(format!("Auto-scan set to {label}.").into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_collapse_small_roots(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message(
                format!("Collapse small roots (< 5) set to {enabled}.").into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_stop_installer_watch_on_exit(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message(
                format!("Stop installer watch on exit set to {enabled}.").into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_default_watcher_mode_changed(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            let label = if idx == 1 { "Auto" } else { "Manual" };
            ui.set_settings_status_message(format!("Default watcher mode set to {label}.").into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_add_installer_watch_root(move || {
        if let Some(ui) = ui_weak.upgrade() {
            let model = ui.get_settings_installer_watch_roots();
            let mut items: Vec<SharedString> = (0..model.row_count())
                .filter_map(|i| model.row_data(i))
                .collect();
            let demo_extra = SharedString::from(r"D:\CustomApps");
            if !items.contains(&demo_extra) {
                items.push(demo_extra);
            }
            ui.set_settings_installer_watch_roots(ModelRc::from(Rc::new(VecModel::from(items))));
            ui.set_settings_status_message("Added installer watched root: D:\\CustomApps.".into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_remove_installer_watch_root(move |path| {
        if let Some(ui) = ui_weak.upgrade() {
            let model = ui.get_settings_installer_watch_roots();
            let items: Vec<SharedString> = (0..model.row_count())
                .filter_map(|i| model.row_data(i))
                .filter(|p| !p.as_str().eq_ignore_ascii_case(path.as_str()))
                .collect();
            ui.set_settings_installer_watch_roots(ModelRc::from(Rc::new(VecModel::from(items))));
            ui.set_settings_status_message(format!("Removed {path}.").into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_reset_installer_watch_roots(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_installer_watch_roots(ModelRc::from(Rc::new(VecModel::from(
                default_demo_install_roots(),
            ))));
            ui.set_settings_status_message("Reset installer watched roots to defaults.".into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_export_backup_requested(move |_, _, _, _, _, _| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message("Backup exported to symling-backup.json.".into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_import_backup_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_restore_dialog_summary("Loaded backup v1 (2 path(s) to validate).".into());
        ui.set_restore_dialog_available_drives(ModelRc::from(Rc::new(VecModel::from(vec![
            SharedString::from(r"C:\"),
            SharedString::from(r"D:\"),
        ]))));
        ui.set_restore_dialog_drive_groups(ModelRc::from(Rc::new(VecModel::from(vec![
            RestoreDriveGroup {
                source_drive: "C:".into(),
                target_drive: "C:".into(),
                target_index: 0,
                drive_exists: true,
                item_count: 1,
            },
            RestoreDriveGroup {
                source_drive: "E:".into(),
                target_drive: "".into(),
                target_index: -1,
                drive_exists: false,
                item_count: 1,
            },
        ]))));
        ui.set_restore_dialog_path_items(ModelRc::from(Rc::new(VecModel::from(vec![
            RestorePathItem {
                id: 1,
                category: "Watchers".into(),
                label: "Watched Root".into(),
                original_path: r"C:\Users\Administrator\Downloads".into(),
                mapped_path: r"C:\Users\Administrator\Downloads".into(),
                source_drive: "C:".into(),
                drive_valid: true,
            },
            RestorePathItem {
                id: 2,
                category: "Settings".into(),
                label: "Default Storage Root".into(),
                original_path: r"E:\SymlingStore".into(),
                mapped_path: r"E:\SymlingStore".into(),
                source_drive: "E:".into(),
                drive_valid: false,
            },
        ]))));
        ui.set_restore_dialog_can_apply(false);
        ui.set_restore_dialog_error("Remap missing drive E:\\ before applying restore.".into());
        ui.set_restore_dialog_open(true);
    });

    let ui_weak = ui.as_weak();
    ui.on_restore_drive_remap_changed(move |src_drv, idx| {
        let Some(ui) = ui_weak.upgrade() else { return };
        if src_drv.as_str() == "E:" && idx >= 0 {
            let target = if idx == 0 { "C:" } else { "D:" };
            ui.set_restore_dialog_drive_groups(ModelRc::from(Rc::new(VecModel::from(vec![
                RestoreDriveGroup {
                    source_drive: "C:".into(),
                    target_drive: "C:".into(),
                    target_index: 0,
                    drive_exists: true,
                    item_count: 1,
                },
                RestoreDriveGroup {
                    source_drive: "E:".into(),
                    target_drive: target.into(),
                    target_index: idx,
                    drive_exists: true,
                    item_count: 1,
                },
            ]))));
            ui.set_restore_dialog_path_items(ModelRc::from(Rc::new(VecModel::from(vec![
                RestorePathItem {
                    id: 1,
                    category: "Watchers".into(),
                    label: "Watched Root".into(),
                    original_path: r"C:\Users\Administrator\Downloads".into(),
                    mapped_path: r"C:\Users\Administrator\Downloads".into(),
                    source_drive: "C:".into(),
                    drive_valid: true,
                },
                RestorePathItem {
                    id: 2,
                    category: "Settings".into(),
                    label: "Default Storage Root".into(),
                    original_path: r"E:\SymlingStore".into(),
                    mapped_path: format!(r"{target}\SymlingStore").into(),
                    source_drive: "E:".into(),
                    drive_valid: true,
                },
            ]))));
            ui.set_restore_dialog_can_apply(true);
            ui.set_restore_dialog_error("".into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_restore_apply_requested(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_restore_dialog_open(false);
            ui.set_settings_status_message("Restore applied.".into());
        }
    });
}
