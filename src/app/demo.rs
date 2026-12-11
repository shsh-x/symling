use super::confirm::ConfirmState;
use super::core::{drive_color_for_letter, sync_dwm_theme, sync_system_accent};
use super::installer::{refresh_installer_root_counts, set_installer_watch_paths_model};
use crate::{
    AppWindow, DiskInfo, DriveSourceDot, HistoryTxItem, HistoryUiItem, InstallDetectedItem,
    InstallerRootItem, RestoreDriveGroup, RestorePathItem, SortRuleItem, SymlinkFolderItem,
    SymlinkRootItem, WatchRootItem,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

pub(crate) fn setup_demo_mode(ui: &AppWindow) {
    let confirm = ConfirmState::default();
    confirm.bind(ui);

    ui.set_symlinks_is_demo(true);
    ui.set_settings_default_target_dir("D:\\SymlingStore".into());
    ui.set_settings_db_path("C:\\Users\\Administrator\\AppData\\Local\\Symling\\symling.db".into());
    ui.set_settings_app_version(env!("CARGO_PKG_VERSION").into());
    ui.set_settings_installer_watch_roots(ModelRc::from(Rc::new(VecModel::from(vec![
        SharedString::from(r"C:\Users\Administrator\AppData\Roaming"),
        SharedString::from(r"C:\Users\Administrator\AppData\Local"),
        SharedString::from(r"C:\Users\Administrator\AppData\LocalLow"),
        SharedString::from(r"C:\Users\Administrator\Documents"),
        SharedString::from(r"C:\ProgramData"),
    ]))));
    sync_system_accent(ui);
    ui.invoke_apply_theme(ui.get_settings_theme_index());

    let roaming_root = "C:\\Users\\Administrator\\AppData\\Roaming";
    let local_root = "C:\\Users\\Administrator\\AppData\\Local";

    let demo_roots = vec![
        SymlinkRootItem {
            id: 1,
            path: roaming_root.into(),
            expanded: true,
            is_scanning: false,
            folder_count: 3,
            linked_count: 1,
            whitelisted_count: 0,
        },
        SymlinkRootItem {
            id: 2,
            path: local_root.into(),
            expanded: true,
            is_scanning: false,
            folder_count: 3,
            linked_count: 1,
            whitelisted_count: 1,
        },
    ];
    ui.set_symlinks_roots(ModelRc::from(Rc::new(VecModel::from(demo_roots))));

    let demo_folders = vec![
        SymlinkFolderItem {
            root_path: roaming_root.into(),
            name: "SuperLongApplicationVendorNameThatExceedsNormalColumnWidths_EnterpriseEdition_v2026.12_Build99887766".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\SuperLongCompanyName\\ExtremelyNestedSubfolderStructure\\Cache\\Telemetry\\v4\\Profiles\\Default\\LocalStorage\\IndexedDB\\https_app.example.internal_0.indexeddb.leveldb".into(),
            target_path: "".into(),
            size_text: "150.0 GB".into(),
            file_count_text: "1,428,571 files".into(),
            status_kind: "normal".into(),
            status_text: "Normal".into(),
            is_linked: false,
            is_whitelisted: false,
            is_locked: false,
        },
        SymlinkFolderItem {
            root_path: local_root.into(),
            name: "Google\\Chrome\\User Data".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\Google\\Chrome\\User Data".into(),
            target_path: "".into(),
            size_text: "12.8 GB".into(),
            file_count_text: "45,102 files".into(),
            status_kind: "locked".into(),
            status_text: "Locked: chrome.exe, crashpad_handler.exe".into(),
            is_linked: false,
            is_whitelisted: false,
            is_locked: true,
        },
        SymlinkFolderItem {
            root_path: local_root.into(),
            name: "NVIDIA".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\NVIDIA".into(),
            target_path: "D:\\SymlingStore\\Local\\NVIDIA".into(),
            size_text: "4.2 GB".into(),
            file_count_text: "1,240 files".into(),
            status_kind: "linked".into(),
            status_text: "Linked".into(),
            is_linked: true,
            is_whitelisted: false,
            is_locked: false,
        },
        SymlinkFolderItem {
            root_path: local_root.into(),
            name: "1Password".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\1Password".into(),
            target_path: "".into(),
            size_text: "248.5 MB".into(),
            file_count_text: "312 files".into(),
            status_kind: "whitelisted".into(),
            status_text: "Whitelisted".into(),
            is_linked: false,
            is_whitelisted: true,
            is_locked: false,
        },
        SymlinkFolderItem {
            root_path: roaming_root.into(),
            name: "VeryLongJunctionTargetTest_AudioWorkstationPlugins_VST3_Bundle".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\VeryLongJunctionTargetTest_AudioWorkstationPlugins_VST3_Bundle".into(),
            target_path: "E:\\ExternalNVMe\\VeryLongStoreDirectoryName\\AudioWorkstationPlugins\\VST3\\Bundle\\Cache".into(),
            size_text: "0 B".into(),
            file_count_text: "0 files".into(),
            status_kind: "linked".into(),
            status_text: "Linked".into(),
            is_linked: true,
            is_whitelisted: false,
            is_locked: false,
        },
        SymlinkFolderItem {
            root_path: roaming_root.into(),
            name: "EmptyCacheFolder".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\EmptyCacheFolder".into(),
            target_path: "".into(),
            size_text: "0 B".into(),
            file_count_text: "0 files".into(),
            status_kind: "normal".into(),
            status_text: "Normal".into(),
            is_linked: false,
            is_whitelisted: false,
            is_locked: false,
        },
    ];
    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(demo_folders))));

    let demo_custom_links = vec![SymlinkFolderItem {
        root_path: "".into(),
        name: "LargeModPack".into(),
        path: "C:\\Games\\SkyrimSE\\LargeModPack".into(),
        target_path: "D:\\SymlingStore\\Games\\LargeModPack".into(),
        size_text: "38.4 GB".into(),
        file_count_text: "Custom Link".into(),
        status_kind: "linked".into(),
        status_text: "Linked".into(),
        is_linked: true,
        is_whitelisted: false,
        is_locked: false,
    }];
    ui.set_symlinks_custom_links(ModelRc::from(Rc::new(VecModel::from(demo_custom_links))));

    let ui_weak = ui.as_weak();
    ui.on_toggle_symlink_root_expanded(move |root_id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_symlinks_roots();
        let mut updated = Vec::with_capacity(model.row_count());
        for i in 0..model.row_count() {
            if let Some(mut r) = model.row_data(i) {
                if r.id == root_id {
                    r.expanded = !r.expanded;
                }
                updated.push(r);
            }
        }
        ui.set_symlinks_roots(ModelRc::from(Rc::new(VecModel::from(updated))));
    });

    let ui_weak = ui.as_weak();
    ui.on_scan_symlinks_requested(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_symlinks_status_banner("Scan completed.".into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_open_move_dialog_requested(move |src_path, is_custom_link| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let src_name = Path::new(src_path.as_str())
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Folder".to_string());
        let subs = vec![
            SharedString::from("Caches"),
            SharedString::from("Games"),
            SharedString::from("Local"),
        ];
        ui.set_move_dialog_src_path(src_path);
        ui.set_move_dialog_src_name(src_name.clone().into());
        ui.set_move_dialog_store_root(ui.get_settings_default_target_dir());
        ui.set_move_dialog_subfolders(ModelRc::from(Rc::new(VecModel::from(subs))));
        ui.set_move_dialog_selected_subfolder("".into());
        ui.set_move_dialog_rename_enabled(false);
        ui.set_move_dialog_custom_name(src_name.into());
        ui.set_move_dialog_creating_folder(false);
        ui.set_move_dialog_new_folder_name("".into());
        ui.set_move_dialog_error("".into());
        ui.set_move_dialog_is_custom_link(is_custom_link);
        ui.set_move_dialog_open(true);
    });

    let ui_weak = ui.as_weak();
    ui.on_move_dialog_create_subfolder(move |name| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            ui.set_move_dialog_error("Enter a valid subfolder name.".into());
            return;
        }
        let model = ui.get_move_dialog_subfolders();
        let mut subs: Vec<SharedString> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .collect();
        if !subs.iter().any(|s| s.as_str().eq_ignore_ascii_case(&trimmed)) {
            subs.push(SharedString::from(trimmed.clone()));
        }
        ui.set_move_dialog_subfolders(ModelRc::from(Rc::new(VecModel::from(subs))));
        ui.set_move_dialog_selected_subfolder(trimmed.into());
        ui.set_move_dialog_creating_folder(false);
        ui.set_move_dialog_new_folder_name("".into());
        ui.set_move_dialog_error("".into());
    });

    let ui_weak = ui.as_weak();
    let confirm_move = confirm.clone();
    ui.on_move_and_link_confirmed(move |src_path, target_base, target_name, is_custom_link| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_move_dialog_open(false);
        let dst = format!(
            "{}\\{}",
            target_base.trim().trim_end_matches('\\'),
            target_name.trim()
        );
        let detail = format!("{src_path}\n-> {dst}");
        let src_owned = src_path.to_string();
        confirm_move.confirm_or_run(
            &ui,
            "Move & Link Folder",
            "Move this folder to the target store and replace it with an NTFS Junction?",
            &detail,
            "Move & Link",
            move |ui| {
                apply_demo_move_and_link(ui, &src_owned, &dst, is_custom_link);
            },
        );
    });

    let ui_weak = ui.as_weak();
    let confirm_wl = confirm.clone();
    ui.on_toggle_whitelist_requested(move |folder_path, currently_wl| {
        let Some(ui) = ui_weak.upgrade() else { return };
        if currently_wl {
            apply_demo_whitelist(&ui, &folder_path, false, false);
            return;
        }
        let model = ui.get_symlinks_folders();
        let custom_model = ui.get_symlinks_custom_links();
        let inst_model = ui.get_installer_detected_folders();
        let linked_target = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .chain((0..custom_model.row_count()).filter_map(|i| custom_model.row_data(i)))
            .find(|item| item.path == folder_path && item.is_linked)
            .map(|item| item.target_path.to_string())
            .or_else(|| {
                (0..inst_model.row_count())
                    .filter_map(|i| inst_model.row_data(i))
                    .find(|item| item.path == folder_path && item.is_reparse_point)
                    .map(|item| item.target_path.to_string())
            });

        if let Some(target_path) = linked_target {
            let detail = format!("{folder_path}\nTarget: {target_path}");
            let path_restore = folder_path.to_string();
            let path_only = folder_path.to_string();
            confirm_wl.ask_choice(
                &ui,
                "Folder is Already Linked",
                "This folder is currently an NTFS Junction. Restore the folder back to its original location before whitelisting, or whitelist the link as-is?",
                &detail,
                "Restore & Whitelist",
                "Whitelist only",
                move |ui| {
                    apply_demo_whitelist(ui, &path_restore, true, true);
                },
                move |ui| {
                    apply_demo_whitelist(ui, &path_only, true, false);
                },
            );
            return;
        }
        apply_demo_whitelist(&ui, &folder_path, true, false);
    });

    let ui_weak = ui.as_weak();
    ui.on_reveal_in_explorer_requested(move |path| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_symlinks_status_banner(
                format!("Revealed {path} in Windows Explorer.").into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_add_custom_link_requested(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_symlinks_status_banner(
                "Native folder picker is unavailable.".into(),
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
        ui.set_settings_status_message(
            format!("Saved default target directory: {trimmed}")
                .into(),
        );
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_auto_start_watchers(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message(
                format!("Auto-start watchers set to {enabled}.")
                    .into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_confirm_destructive_actions(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message(
                format!("Confirm destructive actions set to {enabled}.")
                    .into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_advanced_mode(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message(
                format!("Advanced mode set to {enabled}.").into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_theme_changed(move |idx| {
        if let Some(ui) = ui_weak.upgrade() {
            sync_dwm_theme(&ui);
            let label = match idx {
                1 => "Light",
                2 => "Dark",
                _ => "Auto",
            };
            ui.set_settings_status_message(
                format!("Theme set to {label}.").into(),
            );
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
            ui.set_settings_installer_watch_roots(ModelRc::from(Rc::new(VecModel::from(vec![
                SharedString::from(r"C:\Users\Administrator\AppData\Roaming"),
                SharedString::from(r"C:\Users\Administrator\AppData\Local"),
                SharedString::from(r"C:\Users\Administrator\AppData\LocalLow"),
                SharedString::from(r"C:\Users\Administrator\Documents"),
                SharedString::from(r"C:\ProgramData"),
            ]))));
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

    setup_demo_watchers(ui, confirm.clone());
    setup_demo_installer(ui);
    setup_demo_disks_and_history(ui, confirm);
}

fn apply_demo_move_and_link(ui: &AppWindow, src_path: &str, dst: &str, is_custom_link: bool) {
    let model = ui.get_symlinks_folders();
    let mut updated = Vec::with_capacity(model.row_count());
    for i in 0..model.row_count() {
        if let Some(mut item) = model.row_data(i) {
            if item.path.as_str() == src_path {
                item.is_linked = true;
                item.target_path = dst.into();
                item.status_kind = "linked".into();
                item.status_text = "Linked".into();
            }
            updated.push(item);
        }
    }
    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
    if is_custom_link {
        let custom = ui.get_symlinks_custom_links();
        let mut custom_vec: Vec<SymlinkFolderItem> = (0..custom.row_count())
            .filter_map(|i| custom.row_data(i))
            .collect();
        let name = Path::new(src_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| src_path.to_string());
        custom_vec.push(SymlinkFolderItem {
            root_path: "".into(),
            name: name.into(),
            path: src_path.into(),
            target_path: dst.into(),
            size_text: "—".into(),
            file_count_text: "Custom Link".into(),
            status_kind: "linked".into(),
            status_text: "Linked".into(),
            is_linked: true,
            is_whitelisted: false,
            is_locked: false,
        });
        ui.set_symlinks_custom_links(ModelRc::from(Rc::new(VecModel::from(custom_vec))));
    }
    ui.set_symlinks_status_banner(
        format!("Moved & linked: {src_path} -> {dst}.").into(),
    );

    let inst_model = ui.get_installer_detected_folders();
    let inst_updated: Vec<InstallDetectedItem> = (0..inst_model.row_count())
        .filter_map(|i| inst_model.row_data(i))
        .map(|mut item| {
            if item.path.as_str() == src_path {
                item.is_reparse_point = true;
                item.target_path = dst.into();
                item.status_kind = "linked".into();
                item.status_text = "Linked".into();
            }
            item
        })
        .collect();
    ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(inst_updated))));
}

fn apply_demo_whitelist(ui: &AppWindow, folder_path: &str, new_wl: bool, restore_junction: bool) {
    let update_list = |items: Vec<SymlinkFolderItem>| -> Vec<SymlinkFolderItem> {
        items
            .into_iter()
            .map(|mut item| {
                if item.path.as_str() == folder_path {
                    item.is_whitelisted = new_wl;
                    if restore_junction {
                        item.is_linked = false;
                        item.target_path = "".into();
                    }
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
    };

    let model = ui.get_symlinks_folders();
    let folders: Vec<SymlinkFolderItem> = (0..model.row_count())
        .filter_map(|i| model.row_data(i))
        .collect();
    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(update_list(folders)))));

    let custom = ui.get_symlinks_custom_links();
    let custom_items: Vec<SymlinkFolderItem> = (0..custom.row_count())
        .filter_map(|i| custom.row_data(i))
        .collect();
    ui.set_symlinks_custom_links(ModelRc::from(Rc::new(VecModel::from(update_list(custom_items)))));

    let inst_model = ui.get_installer_detected_folders();
    let inst_updated: Vec<InstallDetectedItem> = (0..inst_model.row_count())
        .filter_map(|i| inst_model.row_data(i))
        .map(|mut item| {
            if item.path.as_str() == folder_path {
                item.is_whitelisted = new_wl;
                if restore_junction {
                    item.is_reparse_point = false;
                    item.target_path = "".into();
                }
                if new_wl {
                    item.status_kind = "whitelisted".into();
                    item.status_text = "Whitelisted".into();
                } else if item.is_reparse_point {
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
    ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(inst_updated))));

    if restore_junction {
        ui.set_symlinks_status_banner(
            format!("Restored folder and whitelisted: {folder_path}.").into(),
        );
    } else if new_wl {
        ui.set_symlinks_status_banner(
            format!("Whitelisted: {folder_path}.").into(),
        );
    }
}

fn sync_demo_watchers_ui(
    ui: &AppWindow,
    global_rules: &[SortRuleItem],
    assignments: &[(i32, i32, bool, i32)],
) {
    let mut counts: HashMap<i32, i32> = HashMap::new();
    for &(rid, _, enabled, _) in assignments {
        if enabled {
            *counts.entry(rid).or_insert(0) += 1;
        }
    }
    let model = ui.get_watchers_roots();
    let updated_roots: Vec<WatchRootItem> = (0..model.row_count())
        .filter_map(|i| model.row_data(i))
        .map(|mut wr| {
            wr.rule_count = *counts.get(&wr.id).unwrap_or(&0);
            wr
        })
        .collect();
    ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(updated_roots))));

    if ui.get_sort_rules_dialog_open() {
        let rid = ui.get_sort_rules_dialog_root_id();
        let mut root_assigns: Vec<(i32, bool, i32)> = assignments
            .iter()
            .filter(|&&(r, _, _, _)| r == rid)
            .map(|&(_, rule_id, enabled, prio)| (rule_id, enabled, prio))
            .collect();
        root_assigns.sort_by_key(|&(rule_id, _, prio)| (prio, rule_id));

        let mut items = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (rule_id, enabled, prio) in root_assigns {
            if let Some(rule) = global_rules.iter().find(|g| g.id == rule_id) {
                let mut item = rule.clone();
                item.enabled = enabled;
                item.assigned = true;
                item.priority = prio;
                items.push(item);
                seen.insert(rule_id);
            }
        }
        for rule in global_rules {
            if !seen.contains(&rule.id) {
                let mut item = rule.clone();
                item.enabled = false;
                item.assigned = false;
                item.priority = 0;
                items.push(item);
            }
        }
        ui.set_sort_rules_dialog_rules(ModelRc::from(Rc::new(VecModel::from(items))));
    }

    if ui.get_global_rules_dialog_open() {
        let items: Vec<SortRuleItem> = global_rules.to_vec();
        ui.set_global_rules_dialog_rules(ModelRc::from(Rc::new(VecModel::from(items))));
    }
}

fn setup_demo_watchers(ui: &AppWindow, confirm: ConfirmState) {
    ui.set_global_rules_dialog_new_target_dir("D:\\SymlingStore\\Sorted".into());

    let demo_roots = vec![
        WatchRootItem {
            id: 1,
            path: "C:\\Users\\Administrator\\Downloads".into(),
            enabled: true,
            is_active: true,
            rule_count: 1,
        },
        WatchRootItem {
            id: 2,
            path: "C:\\Users\\Administrator\\AppData\\Local\\Temp\\LongNestedWorkspaceRoot\\BuildArtifacts\\Telemetry".into(),
            enabled: true,
            is_active: false,
            rule_count: 1,
        },
    ];
    let global_rules = Arc::new(Mutex::new(vec![
        SortRuleItem {
            id: 1,
            name: "Archive Large Installers".into(),
            match_kind: 1,
            match_kind_text: "File Extension".into(),
            pattern: "iso".into(),
            target_dir: "D:\\SymlingStore\\ISOs".into(),
            action_kind: 1,
            action_kind_text: "Move only".into(),
            enabled: true,
            assigned: false,
            priority: 0,
        },
        SortRuleItem {
            id: 2,
            name: "Offload Very Long Cache And Telemetry Folders Across Nested Build Workspaces".into(),
            match_kind: 0,
            match_kind_text: "Folder Glob".into(),
            pattern: "*Cache*_Telemetry_ShaderPack_v2026_*".into(),
            target_dir: "E:\\ExternalNVMe\\VeryLongStoreDirectoryName\\TempCaches\\BuildArtifacts\\Offloaded".into(),
            action_kind: 0,
            action_kind_text: "Move & Link".into(),
            enabled: true,
            assigned: false,
            priority: 0,
        },
    ]));
    // (root_id, rule_id, enabled, priority)
    let assignments = Arc::new(Mutex::new(vec![(1_i32, 1_i32, true, 10_i32), (2, 2, true, 10)]));

    ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(demo_roots))));

    let ui_weak = ui.as_weak();
    ui.on_add_watch_root_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let is_active = ui.get_settings_advanced_mode();
        let model = ui.get_watchers_roots();
        let next_id = (0..model.row_count())
            .filter_map(|i| model.row_data(i).map(|r| r.id))
            .max()
            .unwrap_or(0)
            + 1;
        let mut items: Vec<WatchRootItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .collect();
        let path = format!("C:\\Users\\Administrator\\DemoWatchFolder_{next_id}");
        items.push(WatchRootItem {
            id: next_id,
            path: path.clone().into(),
            enabled: true,
            is_active,
            rule_count: 0,
        });
        ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(items))));
        ui.set_watchers_status_message(
            format!("Added watched folder: {path}.").into(),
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
                }
                r
            })
            .collect();
        ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(items))));
    });

    let ui_weak = ui.as_weak();
    let confirm_rm_root = confirm.clone();
    let rules_rm_root = Arc::clone(&global_rules);
    let assign_rm_root = Arc::clone(&assignments);
    ui.on_remove_watch_root_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_watchers_roots();
        let detail = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .find(|r| r.id == id)
            .map(|r| r.path.to_string())
            .unwrap_or_else(|| format!("Watch root #{id}"));
        let rules_ref = Arc::clone(&rules_rm_root);
        let assign_ref = Arc::clone(&assign_rm_root);
        confirm_rm_root.confirm_or_run(
            &ui,
            "Remove Watched Folder",
            "Remove this watched folder from Watchers? Global rules will remain intact.",
            &detail,
            "Remove",
            move |ui| {
                let model = ui.get_watchers_roots();
                let items: Vec<WatchRootItem> = (0..model.row_count())
                    .filter_map(|i| model.row_data(i))
                    .filter(|r| r.id != id)
                    .collect();
                ui.set_watchers_roots(ModelRc::from(Rc::new(VecModel::from(items))));
                if let (Ok(g), Ok(mut a)) = (rules_ref.lock(), assign_ref.lock()) {
                    a.retain(|&(r, _, _, _)| r != id);
                    sync_demo_watchers_ui(ui, &g, &a);
                }
                if ui.get_sort_rules_dialog_open() && ui.get_sort_rules_dialog_root_id() == id {
                    ui.set_sort_rules_dialog_open(false);
                }
                ui.set_watchers_status_message("Removed watched folder.".into());
            },
        );
    });

    let ui_weak = ui.as_weak();
    let rules_open = Arc::clone(&global_rules);
    let assign_open = Arc::clone(&assignments);
    ui.on_open_sort_rules_requested(move |root_id, root_path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_sort_rules_dialog_root_id(root_id);
        ui.set_sort_rules_dialog_root_path(root_path);
        ui.set_sort_rules_dialog_error("".into());
        ui.set_sort_rules_dialog_open(true);
        if let (Ok(g), Ok(a)) = (rules_open.lock(), assign_open.lock()) {
            sync_demo_watchers_ui(&ui, &g, &a);
        }
    });

    let ui_weak = ui.as_weak();
    let rules_up = Arc::clone(&global_rules);
    let assign_up = Arc::clone(&assignments);
    ui.on_move_sort_rule_up_requested(move |rule_id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let (Ok(g), Ok(mut a)) = (rules_up.lock(), assign_up.lock()) else { return };
        let rid = ui.get_sort_rules_dialog_root_id();
        let mut root_list: Vec<(i32, i32, bool, i32)> =
            a.iter().filter(|&&(r, _, _, _)| r == rid).copied().collect();
        root_list.sort_by_key(|&(_, id, _, prio)| (prio, id));
        if let Some(idx) = root_list.iter().position(|&(_, id, _, _)| id == rule_id) {
            if idx > 0 {
                root_list.swap(idx, idx - 1);
                for (i, item) in root_list.iter_mut().enumerate() {
                    item.3 = ((i as i32) + 1) * 10;
                }
                a.retain(|&(r, _, _, _)| r != rid);
                a.extend(root_list);
                sync_demo_watchers_ui(&ui, &g, &a);
            }
        }
    });

    let ui_weak = ui.as_weak();
    let rules_down = Arc::clone(&global_rules);
    let assign_down = Arc::clone(&assignments);
    ui.on_move_sort_rule_down_requested(move |rule_id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let (Ok(g), Ok(mut a)) = (rules_down.lock(), assign_down.lock()) else { return };
        let rid = ui.get_sort_rules_dialog_root_id();
        let mut root_list: Vec<(i32, i32, bool, i32)> =
            a.iter().filter(|&&(r, _, _, _)| r == rid).copied().collect();
        root_list.sort_by_key(|&(_, id, _, prio)| (prio, id));
        if let Some(idx) = root_list.iter().position(|&(_, id, _, _)| id == rule_id) {
            if idx + 1 < root_list.len() {
                root_list.swap(idx, idx + 1);
                for (i, item) in root_list.iter_mut().enumerate() {
                    item.3 = ((i as i32) + 1) * 10;
                }
                a.retain(|&(r, _, _, _)| r != rid);
                a.extend(root_list);
                sync_demo_watchers_ui(&ui, &g, &a);
            }
        }
    });

    let ui_weak = ui.as_weak();
    let rules_toggle = Arc::clone(&global_rules);
    let assign_toggle = Arc::clone(&assignments);
    ui.on_toggle_sort_rule_enabled_requested(move |rule_id, enabled| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let (Ok(g), Ok(mut a)) = (rules_toggle.lock(), assign_toggle.lock()) else { return };
        let rid = ui.get_sort_rules_dialog_root_id();
        if let Some(entry) = a.iter_mut().find(|&&mut (r, id, _, _)| r == rid && id == rule_id) {
            entry.2 = enabled;
        } else if enabled {
            let next_prio = a
                .iter()
                .filter(|&&(r, _, _, _)| r == rid)
                .map(|&(_, _, _, p)| p)
                .max()
                .unwrap_or(0)
                + 10;
            a.push((rid, rule_id, true, next_prio));
        }
        sync_demo_watchers_ui(&ui, &g, &a);
    });

    let ui_weak = ui.as_weak();
    let rules_open_g = Arc::clone(&global_rules);
    let assign_open_g = Arc::clone(&assignments);
    ui.on_open_global_rules_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_global_rules_dialog_editing_id(0);
        ui.set_global_rules_dialog_new_name("".into());
        ui.set_global_rules_dialog_new_pattern("".into());
        ui.set_global_rules_dialog_error("".into());
        ui.set_global_rules_dialog_open(true);
        if let (Ok(g), Ok(a)) = (rules_open_g.lock(), assign_open_g.lock()) {
            sync_demo_watchers_ui(&ui, &g, &a);
        }
    });

    let ui_weak = ui.as_weak();
    let rules_save = Arc::clone(&global_rules);
    let assign_save = Arc::clone(&assignments);
    ui.on_save_global_rule_requested(
        move |rule_id, name, match_idx, pattern, target_dir, action_idx| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let name_str = name.trim().to_string();
            let pattern_str = pattern.trim().to_string();
            let target_str = target_dir.trim().to_string();
            if name_str.is_empty() || pattern_str.is_empty() || target_str.is_empty() {
                ui.set_global_rules_dialog_error(
                    "Enter rule name, pattern, and target directory.".into(),
                );
                return;
            }
            let (Ok(mut g), Ok(a)) = (rules_save.lock(), assign_save.lock()) else { return };
            let match_kind_text = match match_idx {
                1 => "File Extension",
                2 => "Size > MB",
                _ => "Folder Glob",
            };
            let action_kind_text = match action_idx {
                1 => "Move only",
                _ => "Move & Link",
            };
            if rule_id > 0 {
                if let Some(existing) = g.iter_mut().find(|r| r.id == rule_id) {
                    existing.name = name_str.clone().into();
                    existing.match_kind = match_idx;
                    existing.match_kind_text = match_kind_text.into();
                    existing.pattern = pattern_str.into();
                    existing.target_dir = target_str.into();
                    existing.action_kind = action_idx;
                    existing.action_kind_text = action_kind_text.into();
                }
                ui.set_global_rules_dialog_editing_id(0);
                ui.set_watchers_status_message(format!("Updated global rule: {name_str}.").into());
            } else {
                let next_id = g.iter().map(|r| r.id).max().unwrap_or(0) + 1;
                g.push(SortRuleItem {
                    id: next_id,
                    name: name_str.clone().into(),
                    match_kind: match_idx,
                    match_kind_text: match_kind_text.into(),
                    pattern: pattern_str.into(),
                    target_dir: target_str.into(),
                    action_kind: action_idx,
                    action_kind_text: action_kind_text.into(),
                    enabled: true,
                    assigned: false,
                    priority: 0,
                });
                ui.set_watchers_status_message(format!("Added global rule: {name_str}.").into());
            }
            ui.set_global_rules_dialog_new_name("".into());
            ui.set_global_rules_dialog_new_pattern("".into());
            ui.set_global_rules_dialog_error("".into());
            sync_demo_watchers_ui(&ui, &g, &a);
        },
    );

    let ui_weak = ui.as_weak();
    let confirm_rm_rule = confirm;
    let rules_rm = Arc::clone(&global_rules);
    let assign_rm = Arc::clone(&assignments);
    ui.on_remove_global_rule_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let detail = rules_rm
            .lock()
            .ok()
            .and_then(|g| {
                g.iter()
                    .find(|r| r.id == id)
                    .map(|r| format!("{} ({} -> {})", r.name, r.pattern, r.target_dir))
            })
            .unwrap_or_else(|| format!("Auto-sort rule #{id}"));
        let rules_ref = Arc::clone(&rules_rm);
        let assign_ref = Arc::clone(&assign_rm);
        confirm_rm_rule.confirm_or_run(
            &ui,
            "Delete Global Rule",
            "Delete this global auto-sort rule from all watched folders?",
            &detail,
            "Delete",
            move |ui| {
                if let (Ok(mut g), Ok(mut a)) = (rules_ref.lock(), assign_ref.lock()) {
                    g.retain(|r| r.id != id);
                    a.retain(|&(_, rule_id, _, _)| rule_id != id);
                    if ui.get_global_rules_dialog_editing_id() == id {
                        ui.set_global_rules_dialog_editing_id(0);
                        ui.set_global_rules_dialog_new_name("".into());
                        ui.set_global_rules_dialog_new_pattern("".into());
                    }
                    sync_demo_watchers_ui(ui, &g, &a);
                }
                ui.set_watchers_status_message("Deleted global rule.".into());
            },
        );
    });

    let ui_weak = ui.as_weak();
    ui.on_global_rules_browse_target_dir_requested(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_global_rules_dialog_error(
                "Native folder picker is unavailable.".into(),
            );
        }
    });
}

fn setup_demo_installer(ui: &AppWindow) {
    let demo_roots = vec![
        PathBuf::from("C:\\Users\\Administrator\\AppData\\Roaming"),
        PathBuf::from("C:\\Users\\Administrator\\AppData\\Local"),
        PathBuf::from("C:\\Users\\Administrator\\AppData\\LocalLow"),
        PathBuf::from("C:\\Users\\Administrator\\Documents"),
        PathBuf::from("C:\\ProgramData"),
        PathBuf::from("C:\\Users\\Administrator\\AppData\\Local\\Packages\\VeryLongEnterpriseVendorPackage_8wekyb3d8bbwe\\LocalCache\\Roaming"),
    ];
    let demo_detected = vec![
        InstallDetectedItem {
            name: "CreativeSuite".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\CreativeSuite".into(),
            root: "C:\\Users\\Administrator\\AppData\\Local".into(),
            target_path: "".into(),
            size_text: "3.4 GB".into(),
            file_count_text: "1,842 files".into(),
            status_kind: "normal".into(),
            status_text: "Normal".into(),
            is_reparse_point: false,
            is_whitelisted: false,
        },
        InstallDetectedItem {
            name: "CreativeSuite\\Plug-ins\\VeryLongAssetCacheDirectoryName_2026".into(),
            path: "C:\\ProgramData\\CreativeSuite\\Plug-ins\\VeryLongAssetCacheDirectoryName_2026".into(),
            root: "C:\\ProgramData".into(),
            target_path: "".into(),
            size_text: "820.5 MB".into(),
            file_count_text: "412 files".into(),
            status_kind: "normal".into(),
            status_text: "Normal".into(),
            is_reparse_point: false,
            is_whitelisted: false,
        },
        InstallDetectedItem {
            name: "CreativeSuiteLicensing".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\CreativeSuiteLicensing".into(),
            root: "C:\\Users\\Administrator\\AppData\\Roaming".into(),
            target_path: "".into(),
            size_text: "4.2 MB".into(),
            file_count_text: "18 files".into(),
            status_kind: "whitelisted".into(),
            status_text: "Whitelisted".into(),
            is_reparse_point: false,
            is_whitelisted: true,
        },
    ];
    ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(demo_detected))));
    set_installer_watch_paths_model(ui, &demo_roots);
    refresh_installer_root_counts(ui);
    ui.set_installer_has_reviewed(true);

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

    let ui_weak = ui.as_weak();
    ui.on_installer_launch_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_installer_session_active(true);
        ui.set_installer_session_exited(false);
        ui.set_installer_session_status_text(
            "Active session: CreativeSuiteSetup_v2026.exe".into(),
        );
        ui.set_installer_status_message("".into());
    });

    let ui_weak = ui.as_weak();
    ui.on_installer_finish_review_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_installer_session_active(false);
        ui.set_installer_has_reviewed(true);
        refresh_installer_root_counts(&ui);
        ui.set_installer_status_message("Review finished.".into());
    });

    let ui_weak = ui.as_weak();
    ui.on_installer_cancel_session_requested(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        ui.set_installer_session_active(false);
        ui.set_installer_session_exited(false);
        ui.set_installer_status_message("Session cancelled.".into());
    });
}

fn setup_demo_disks_and_history(ui: &AppWindow, confirm: ConfirmState) {
    // Demo Disks with drive color dots and source-drive linked folder tooltips
    let demo_disks = vec![
        DiskInfo {
            letter: "C:".into(),
            name: "System".into(),
            drive_type: "Fixed".into(),
            filesystem: "NTFS".into(),
            used_text: "312.4 GB".into(),
            total_text: "476.0 GB".into(),
            free_text: "163.6 GB free".into(),
            usage_ratio: 0.656,
            usage_percent: "66%".into(),
            has_space: true,
            drive_color: drive_color_for_letter("C:"),
            source_dots: ModelRc::default(),
        },
        DiskInfo {
            letter: "D:".into(),
            name: "SymlingStore".into(),
            drive_type: "Fixed".into(),
            filesystem: "NTFS".into(),
            used_text: "420.0 GB".into(),
            total_text: "1.82 TB".into(),
            free_text: "1.40 TB free".into(),
            usage_ratio: 0.225,
            usage_percent: "23%".into(),
            has_space: true,
            drive_color: drive_color_for_letter("D:"),
            source_dots: ModelRc::from(Rc::new(VecModel::from(vec![DriveSourceDot {
                color: drive_color_for_letter("C:"),
                tooltip: "2 folders moved from C:".into(),
            }]))),
        },
        DiskInfo {
            letter: "E:".into(),
            name: "ExternalNVMe".into(),
            drive_type: "Fixed".into(),
            filesystem: "NTFS".into(),
            used_text: "128.0 GB".into(),
            total_text: "931.5 GB".into(),
            free_text: "803.5 GB free".into(),
            usage_ratio: 0.137,
            usage_percent: "14%".into(),
            has_space: true,
            drive_color: drive_color_for_letter("E:"),
            source_dots: ModelRc::from(Rc::new(VecModel::from(vec![DriveSourceDot {
                color: drive_color_for_letter("C:"),
                tooltip: "1 folder moved from C:".into(),
            }]))),
        },
    ];
    ui.set_disks(ModelRc::from(Rc::new(VecModel::from(demo_disks))));

    // Demo History (visible when Advanced mode is enabled in Settings)
    let demo_txs = vec![
        HistoryTxItem {
            id: 12,
            kind_text: "Move & Link".into(),
            status_text: "Committed".into(),
            status_kind: "committed".into(),
            src_path: "C:\\Games\\SkyrimSE\\LargeModPack".into(),
            dst_path: "D:\\SymlingStore\\Games\\LargeModPack".into(),
            time_text: "2026-12-10 18:42 UTC".into(),
            can_undo: true,
        },
        HistoryTxItem {
            id: 11,
            kind_text: "Move & Link".into(),
            status_text: "Committed".into(),
            status_kind: "committed".into(),
            src_path: "C:\\Users\\Administrator\\AppData\\Local\\NVIDIA".into(),
            dst_path: "D:\\SymlingStore\\Local\\NVIDIA".into(),
            time_text: "2026-12-10 18:15 UTC".into(),
            can_undo: true,
        },
        HistoryTxItem {
            id: 10,
            kind_text: "Move only".into(),
            status_text: "Rolled back".into(),
            status_kind: "rolled_back".into(),
            src_path: "C:\\Users\\Administrator\\Downloads\\OldSetup.exe".into(),
            dst_path: "D:\\SymlingStore\\Sorted\\Installers\\OldSetup.exe".into(),
            time_text: "2026-12-09 14:03 UTC".into(),
            can_undo: false,
        },
    ];
    ui.set_history_tx_items(ModelRc::from(Rc::new(VecModel::from(demo_txs))));

    let demo_ui_history = vec![
        HistoryUiItem {
            id: 5,
            action_text: "Add Sort Rule".into(),
            summary: "Added sort rule: Installers (*.exe -> D:\\SymlingStore\\Sorted\\Installers)".into(),
            target_path: "C:\\Users\\Administrator\\Downloads".into(),
            time_text: "2026-12-10 18:05 UTC".into(),
            reverted: false,
            can_undo: true,
        },
        HistoryUiItem {
            id: 4,
            action_text: "Add Watch Root".into(),
            summary: "Added watched folder: C:\\Users\\Administrator\\Downloads".into(),
            target_path: "C:\\Users\\Administrator\\Downloads".into(),
            time_text: "2026-12-10 18:04 UTC".into(),
            reverted: false,
            can_undo: true,
        },
        HistoryUiItem {
            id: 3,
            action_text: "Add Whitelist".into(),
            summary: "Whitelisted: C:\\Users\\Administrator\\AppData\\Local\\1Password".into(),
            target_path: "C:\\Users\\Administrator\\AppData\\Local\\1Password".into(),
            time_text: "2026-12-10 17:50 UTC".into(),
            reverted: false,
            can_undo: true,
        },
    ];
    ui.set_history_ui_items(ModelRc::from(Rc::new(VecModel::from(demo_ui_history))));

    let ui_weak = ui.as_weak();
    ui.on_history_refresh_requested(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_history_status_message("History refreshed.".into());
        }
    });

    let ui_weak = ui.as_weak();
    let confirm_demo_tx = confirm.clone();
    ui.on_history_undo_tx_requested(move |tx_id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        confirm_demo_tx.confirm_or_run(
            &ui,
            "Undo File Operation",
            "Roll back this transaction?",
            &format!("Transaction #{tx_id}"),
            "Undo",
            move |ui| {
                let model = ui.get_history_tx_items();
                let updated: Vec<HistoryTxItem> = (0..model.row_count())
                    .filter_map(|i| model.row_data(i))
                    .map(|mut item| {
                        if item.id == tx_id {
                            item.status_kind = "rolled_back".into();
                            item.status_text = "Rolled back".into();
                            item.can_undo = false;
                        }
                        item
                    })
                    .collect();
                ui.set_history_tx_items(ModelRc::from(Rc::new(VecModel::from(updated))));
                ui.set_history_status_message(
                    format!("Rolled back transaction #{tx_id}.").into(),
                );
            },
        );
    });

    let ui_weak = ui.as_weak();
    ui.on_history_undo_ui_requested(move |entry_id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let ids_to_revert = if entry_id == 4 { vec![5, 4] } else { vec![entry_id] };
        let run_demo_ui_undo = move |ui: &AppWindow| {
            let model = ui.get_history_ui_items();
            let updated: Vec<HistoryUiItem> = (0..model.row_count())
                .filter_map(|i| model.row_data(i))
                .map(|mut item| {
                    if ids_to_revert.contains(&item.id) {
                        item.reverted = true;
                        item.can_undo = false;
                    }
                    item
                })
                .collect();
            ui.set_history_ui_items(ModelRc::from(Rc::new(VecModel::from(updated))));
            ui.set_history_status_message(
                format!("Reverted {} UI/config item(s).", ids_to_revert.len()).into(),
            );
        };

        if entry_id == 4 {
            confirm.confirm_always(
                &ui,
                "Undo Co-dependent Changes",
                "Add Watch Root #4 has a co-dependent Sort Rule #5. Undo both items together?",
                "#5 [Add Sort Rule] Installers\n#4 [Add Watch Root] C:\\Users\\Administrator\\Downloads",
                "Undo All",
                run_demo_ui_undo,
            );
        } else {
            confirm.confirm_or_run(
                &ui,
                "Undo Configuration Change",
                "Revert this UI/configuration change?",
                &format!("Entry #{entry_id}"),
                "Undo",
                run_demo_ui_undo,
            );
        }
    });
}
