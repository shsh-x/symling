use super::confirm::ConfirmState;
use super::core::{sync_dwm_theme, sync_system_accent};
use super::installer::set_installer_watch_paths_model;
use crate::{
    AppWindow, InstallDetectedItem, SortRuleItem, SymlinkFolderItem, SymlinkRootItem, WatchRootItem,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub(crate) fn setup_demo_mode(ui: &AppWindow) {
    let confirm = ConfirmState::default();
    confirm.bind(ui);

    ui.set_symlinks_is_demo(true);
    ui.set_settings_default_target_dir("D:\\SymlingStore".into());
    ui.set_settings_db_path("C:\\Users\\Administrator\\AppData\\Local\\Symling\\symling.db".into());
    ui.set_settings_app_version(env!("CARGO_PKG_VERSION").into());
    sync_system_accent(ui);
    ui.invoke_apply_theme(ui.get_settings_theme_index());
    ui.set_symlinks_status_banner(
        "Demo mode (--demo): showing extreme paths, 0 B, 150 GB, Locked, Linked, Whitelisted, and Custom Links."
            .into(),
    );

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
    ui.on_rescan_symlink_root_requested(move |root| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_symlinks_status_banner(
                format!("Demo mode: simulated scan of {} (real disk untouched).", root).into(),
            );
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
        let linked_target = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .chain((0..custom_model.row_count()).filter_map(|i| custom_model.row_data(i)))
            .find(|item| item.path == folder_path && item.is_linked)
            .map(|item| item.target_path.to_string());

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
                format!("Demo mode: would reveal {path} in Windows Explorer.").into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_add_custom_link_requested(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_symlinks_status_banner(
                "Demo mode: native folder picker is disabled in demo mode.".into(),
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
        ui.set_installer_target_base_dir(trimmed.clone().into());
        ui.set_settings_status_message(
            format!("Demo mode: updated default target directory to {trimmed} (not saved to disk).")
                .into(),
        );
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_auto_start_watchers(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message(
                format!("Demo mode: auto-start watchers set to {enabled} (not saved to disk).")
                    .into(),
            );
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_toggle_confirm_destructive_actions(move |enabled| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_settings_status_message(
                format!("Demo mode: confirm destructive actions set to {enabled} (not saved to disk).")
                    .into(),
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
                format!("Demo mode: theme switched to {label} (not saved to disk).").into(),
            );
        }
    });

    setup_demo_watchers(ui, confirm.clone());
    setup_demo_installer(ui, confirm);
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
        format!("Demo mode: simulated Move & Link {src_path} -> {dst}.").into(),
    );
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

    if restore_junction {
        ui.set_symlinks_status_banner(
            format!("Demo mode: simulated restore & whitelist for {folder_path}.").into(),
        );
    } else if new_wl {
        ui.set_symlinks_status_banner(
            format!("Demo mode: whitelisted {folder_path}.").into(),
        );
    }
}

fn setup_demo_watchers(ui: &AppWindow, confirm: ConfirmState) {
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
            path: "C:\\Users\\Administrator\\AppData\\Local\\Temp\\LongNestedWorkspaceRoot\\BuildArtifacts\\Telemetry".into(),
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
            name: "Offload Very Long Cache And Telemetry Folders Across Nested Build Workspaces".into(),
            root_id: 2,
            root_path: "C:\\Users\\Administrator\\AppData\\Local\\Temp\\LongNestedWorkspaceRoot\\BuildArtifacts\\Telemetry".into(),
            priority: 20,
            match_kind_text: "Folder Glob".into(),
            pattern: "*Cache*_Telemetry_ShaderPack_v2026_*".into(),
            target_dir: "E:\\ExternalNVMe\\VeryLongStoreDirectoryName\\TempCaches\\BuildArtifacts\\Offloaded".into(),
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
    let confirm_rm_root = confirm.clone();
    ui.on_remove_watch_root_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_watchers_roots();
        let detail = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .find(|r| r.id == id)
            .map(|r| r.path.to_string())
            .unwrap_or_else(|| format!("Watch root #{id}"));
        confirm_rm_root.confirm_or_run(
            &ui,
            "Remove Watched Folder",
            "Remove this watched folder and all auto-sort rules attached to it?",
            &detail,
            "Remove",
            move |ui| {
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
            },
        );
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
    let confirm_rm_rule = confirm;
    ui.on_remove_sort_rule_requested(move |id| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_watchers_rules();
        let detail = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .find(|r| r.id == id)
            .map(|r| format!("{} ({} -> {})", r.name, r.pattern, r.target_dir))
            .unwrap_or_else(|| format!("Auto-sort rule #{id}"));
        confirm_rm_rule.confirm_or_run(
            &ui,
            "Remove Auto-Sort Rule",
            "Remove this auto-sort rule?",
            &detail,
            "Remove",
            move |ui| {
                let model = ui.get_watchers_rules();
                let rules: Vec<SortRuleItem> = (0..model.row_count())
                    .filter_map(|i| model.row_data(i))
                    .filter(|r| r.id != id)
                    .collect();
                ui.set_watchers_rules(ModelRc::from(Rc::new(VecModel::from(rules))));
                ui.set_watchers_status_message("Demo mode: removed rule.".into());
            },
        );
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

fn setup_demo_installer(ui: &AppWindow, confirm: ConfirmState) {
    let demo_roots = vec![
        PathBuf::from("C:\\Users\\Administrator\\AppData\\Roaming"),
        PathBuf::from("C:\\Users\\Administrator\\AppData\\Local"),
        PathBuf::from("C:\\Users\\Administrator\\AppData\\LocalLow"),
        PathBuf::from("C:\\Users\\Administrator\\Documents"),
        PathBuf::from("C:\\ProgramData"),
        PathBuf::from("C:\\Users\\Administrator\\AppData\\Local\\Packages\\VeryLongEnterpriseVendorPackage_8wekyb3d8bbwe\\LocalCache\\Roaming"),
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
    let confirm_move = confirm.clone();
    ui.on_installer_move_and_link_requested(move |src_path, dst_base| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let name = Path::new(src_path.as_str())
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dst = format!("{}\\{name}", dst_base.trim());
        let detail = format!("{src_path}\n-> {dst}");
        let src_owned = src_path.to_string();
        confirm_move.confirm_or_run(
            &ui,
            "Move & Link Detected Folder",
            "Move this folder to the target store and replace it with an NTFS Junction?",
            &detail,
            "Move & Link",
            move |ui| {
                let model = ui.get_installer_detected_folders();
                let updated: Vec<InstallDetectedItem> = (0..model.row_count())
                    .filter_map(|i| model.row_data(i))
                    .map(|mut item| {
                        if item.path.as_str() == src_owned {
                            item.is_reparse_point = true;
                            item.status_text = format!("Junction -> {dst}").into();
                        }
                        item
                    })
                    .collect();
                ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
                ui.set_installer_status_message(
                    format!("Demo mode: simulated Move & Link -> {dst}").into(),
                );
            },
        );
    });

    let ui_weak = ui.as_weak();
    ui.on_installer_whitelist_requested(move |folder_path| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let model = ui.get_installer_detected_folders();
        let linked_status = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .find(|item| item.path == folder_path && item.is_reparse_point)
            .map(|item| item.status_text.to_string());

        if let Some(status_text) = linked_status {
            let detail = format!("{folder_path}\n{status_text}");
            let path_restore = folder_path.to_string();
            let path_only = folder_path.to_string();
            confirm.ask_choice(
                &ui,
                "Folder is Already Linked",
                "This folder is currently an NTFS Junction. Restore the folder back to its original location before whitelisting, or whitelist the link as-is?",
                &detail,
                "Restore folder & Whitelist",
                "Whitelist only",
                move |ui| {
                    apply_demo_installer_whitelist(ui, &path_restore, true);
                },
                move |ui| {
                    apply_demo_installer_whitelist(ui, &path_only, false);
                },
            );
            return;
        }
        apply_demo_installer_whitelist(&ui, &folder_path, false);
    });
}

fn apply_demo_installer_whitelist(ui: &AppWindow, folder_path: &str, restore_junction: bool) {
    let model = ui.get_installer_detected_folders();
    let updated: Vec<InstallDetectedItem> = (0..model.row_count())
        .filter_map(|i| model.row_data(i))
        .map(|mut item| {
            if item.path.as_str() == folder_path {
                item.is_whitelisted = true;
                if restore_junction {
                    item.is_reparse_point = false;
                }
                item.status_text = "Whitelisted".into();
            }
            item
        })
        .collect();
    ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
    let msg = if restore_junction {
        format!("Demo mode: simulated restore & whitelist {folder_path}")
    } else {
        format!("Demo mode: whitelisted {folder_path}")
    };
    ui.set_installer_status_message(msg.into());
}
