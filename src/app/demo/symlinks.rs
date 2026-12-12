use super::super::confirm::ConfirmState;
use crate::{AppWindow, FolderTreeItem, FolderTreeRootItem};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::path::Path;
use std::rc::Rc;

pub(super) fn setup_demo_symlinks(ui: &AppWindow, confirm: ConfirmState) {
    let roaming_root = "C:\\Users\\Administrator\\AppData\\Roaming";
    let local_root = "C:\\Users\\Administrator\\AppData\\Local";

    let demo_roots = vec![
        FolderTreeRootItem {
            id: 1,
            path: roaming_root.into(),
            expanded: true,
            is_scanning: false,
            folder_count: 3,
            summary_text: "3 folders · 1 Linked".into(),
        },
        FolderTreeRootItem {
            id: 2,
            path: local_root.into(),
            expanded: true,
            is_scanning: false,
            folder_count: 6,
            summary_text: "6 folders · 3 Linked".into(),
        },
    ];
    ui.set_symlinks_roots(ModelRc::from(Rc::new(VecModel::from(demo_roots))));

    let demo_folders = vec![
        FolderTreeItem {
            root_path: roaming_root.into(),
            name: "SuperLongApplicationVendorNameThatExceedsNormalColumnWidths_EnterpriseEdition_v2026.12_Build99887766".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\SuperLongCompanyName\\ExtremelyNestedSubfolderStructure\\Cache\\Telemetry\\v4\\Profiles\\Default\\LocalStorage\\IndexedDB\\https_app.example.internal_0.indexeddb.leveldb".into(),
            target_path: "".into(),
            size_text: "150.0 GB".into(),
            status_text: "Normal".into(),
            is_linked: false,
            is_managed_link: false,
            is_whitelisted: false,
            is_locked: false,
        },
        FolderTreeItem {
            root_path: local_root.into(),
            name: "Google\\Chrome\\User Data".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\Google\\Chrome\\User Data".into(),
            target_path: "".into(),
            size_text: "12.8 GB".into(),
            status_text: "Locked: chrome.exe, crashpad_handler.exe".into(),
            is_linked: false,
            is_managed_link: false,
            is_whitelisted: false,
            is_locked: true,
        },
        FolderTreeItem {
            root_path: local_root.into(),
            name: "NVIDIA".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\NVIDIA".into(),
            target_path: "D:\\SymlingStore\\Local\\NVIDIA".into(),
            size_text: "4.2 GB".into(),
            status_text: "Linked".into(),
            is_linked: true,
            is_managed_link: true,
            is_whitelisted: false,
            is_locked: false,
        },
        FolderTreeItem {
            root_path: local_root.into(),
            name: "1Password".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\1Password".into(),
            target_path: "".into(),
            size_text: "248.5 MB".into(),
            status_text: "Whitelisted".into(),
            is_linked: false,
            is_managed_link: false,
            is_whitelisted: true,
            is_locked: false,
        },
        FolderTreeItem {
            root_path: local_root.into(),
            name: "TmpMinecraftLocalState".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\TmpMinecraftLocalState".into(),
            target_path: "C:\\Users\\Administrator\\AppData\\Local\\Packages\\Microsoft.MinecraftUWP_8wekyb3d8bbwe\\LocalState".into(),
            size_text: "0 B".into(),
            status_text: "Linked".into(),
            is_linked: true,
            is_managed_link: false,
            is_whitelisted: false,
            is_locked: false,
        },
        FolderTreeItem {
            root_path: local_root.into(),
            name: "WindowsStoreAppLink".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\WindowsStoreAppLink".into(),
            target_path: "C:\\Program Files\\WindowsApps\\SharedCache".into(),
            size_text: "0 B".into(),
            status_text: "Whitelisted".into(),
            is_linked: true,
            is_managed_link: false,
            is_whitelisted: true,
            is_locked: false,
        },
        FolderTreeItem {
            root_path: local_root.into(),
            name: "JetBrains".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\JetBrains".into(),
            target_path: "".into(),
            size_text: "1.9 GB".into(),
            status_text: "Normal".into(),
            is_linked: false,
            is_managed_link: false,
            is_whitelisted: false,
            is_locked: false,
        },
        FolderTreeItem {
            root_path: roaming_root.into(),
            name: "VeryLongJunctionTargetTest_AudioWorkstationPlugins_VST3_Bundle".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\VeryLongJunctionTargetTest_AudioWorkstationPlugins_VST3_Bundle".into(),
            target_path: "E:\\ExternalNVMe\\VeryLongStoreDirectoryName\\AudioWorkstationPlugins\\VST3\\Bundle\\Cache".into(),
            size_text: "0 B".into(),
            status_text: "Linked".into(),
            is_linked: true,
            is_managed_link: true,
            is_whitelisted: false,
            is_locked: false,
        },
        FolderTreeItem {
            root_path: roaming_root.into(),
            name: "EmptyCacheFolder".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\EmptyCacheFolder".into(),
            target_path: "".into(),
            size_text: "0 B".into(),
            status_text: "Normal".into(),
            is_linked: false,
            is_managed_link: false,
            is_whitelisted: false,
            is_locked: false,
        },
    ];
    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(demo_folders))));

    let demo_custom_links = vec![FolderTreeItem {
        root_path: "".into(),
        name: "LargeModPack".into(),
        path: "C:\\Games\\SkyrimSE\\LargeModPack".into(),
        target_path: "D:\\SymlingStore\\Games\\LargeModPack".into(),
        size_text: "38.4 GB".into(),
        status_text: "Linked".into(),
        is_linked: true,
        is_managed_link: true,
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
            .find(|item| item.path == folder_path && item.is_linked && item.is_managed_link)
            .map(|item| item.target_path.to_string())
            .or_else(|| {
                (0..inst_model.row_count())
                    .filter_map(|i| inst_model.row_data(i))
                    .find(|item| item.path == folder_path && item.is_linked && item.is_managed_link)
                    .map(|item| item.target_path.to_string())
            });

        if let Some(target_path) = linked_target {
            let detail = format!("{folder_path}\nTarget: {target_path}");
            let path_restore = folder_path.to_string();
            confirm.confirm_or_run(
                &ui,
                "Restore & Whitelist Folder",
                "This folder is a Symling-managed NTFS Junction. Restore the folder back to its original location and add it to the whitelist?",
                &detail,
                "Restore & Whitelist",
                move |ui| {
                    apply_demo_whitelist(ui, &path_restore, true, true);
                },
            );
            return;
        }
        apply_demo_whitelist(&ui, &folder_path, true, false);
    });

    let ui_weak = ui.as_weak();
    ui.on_reveal_in_explorer_requested(move |path| {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_symlinks_status_banner(format!("Revealed {path} in Windows Explorer.").into());
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_add_custom_link_requested(move || {
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_symlinks_status_banner("Native folder picker is unavailable.".into());
        }
    });
}

fn apply_demo_move_and_link(ui: &AppWindow, src_path: &str, dst: &str, is_custom_link: bool) {
    let model = ui.get_symlinks_folders();
    let mut updated = Vec::with_capacity(model.row_count());
    for i in 0..model.row_count() {
        if let Some(mut item) = model.row_data(i) {
            if item.path.as_str() == src_path {
                item.is_linked = true;
                item.is_managed_link = true;
                item.target_path = dst.into();
                item.status_text = "Linked".into();
            }
            updated.push(item);
        }
    }
    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(updated))));
    if is_custom_link {
        let custom = ui.get_symlinks_custom_links();
        let mut custom_vec: Vec<FolderTreeItem> = (0..custom.row_count())
            .filter_map(|i| custom.row_data(i))
            .collect();
        let name = Path::new(src_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| src_path.to_string());
        custom_vec.push(FolderTreeItem {
            root_path: "".into(),
            name: name.into(),
            path: src_path.into(),
            target_path: dst.into(),
            size_text: "—".into(),
            status_text: "Linked".into(),
            is_linked: true,
            is_managed_link: true,
            is_whitelisted: false,
            is_locked: false,
        });
        ui.set_symlinks_custom_links(ModelRc::from(Rc::new(VecModel::from(custom_vec))));
    }
    ui.set_symlinks_status_banner(format!("Moved & linked: {src_path} -> {dst}.").into());

    let inst_model = ui.get_installer_detected_folders();
    let inst_updated: Vec<FolderTreeItem> = (0..inst_model.row_count())
        .filter_map(|i| inst_model.row_data(i))
        .map(|mut item| {
            if item.path.as_str() == src_path {
                item.is_linked = true;
                item.is_managed_link = true;
                item.target_path = dst.into();
                item.status_text = "Linked".into();
            }
            item
        })
        .collect();
    ui.set_installer_detected_folders(ModelRc::from(Rc::new(VecModel::from(inst_updated))));
}

fn apply_demo_whitelist(ui: &AppWindow, folder_path: &str, new_wl: bool, restore_junction: bool) {
    let update_list = |items: Vec<FolderTreeItem>| -> Vec<FolderTreeItem> {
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
                        item.status_text = "Whitelisted".into();
                    } else if item.is_linked {
                        item.status_text = "Linked".into();
                    } else if !item.is_locked {
                        item.status_text = "Normal".into();
                    }
                }
                item
            })
            .collect()
    };

    let model = ui.get_symlinks_folders();
    let folders: Vec<FolderTreeItem> = (0..model.row_count())
        .filter_map(|i| model.row_data(i))
        .collect();
    ui.set_symlinks_folders(ModelRc::from(Rc::new(VecModel::from(update_list(folders)))));

    let custom = ui.get_symlinks_custom_links();
    let custom_items: Vec<FolderTreeItem> = (0..custom.row_count())
        .filter_map(|i| custom.row_data(i))
        .collect();
    ui.set_symlinks_custom_links(ModelRc::from(Rc::new(VecModel::from(update_list(
        custom_items,
    )))));

    let inst_model = ui.get_installer_detected_folders();
    let inst_updated: Vec<FolderTreeItem> = (0..inst_model.row_count())
        .filter_map(|i| inst_model.row_data(i))
        .map(|mut item| {
            if item.path.as_str() == folder_path {
                item.is_whitelisted = new_wl;
                if restore_junction {
                    item.is_linked = false;
                    item.target_path = "".into();
                }
                if new_wl {
                    item.status_text = "Whitelisted".into();
                } else if item.is_linked {
                    item.status_text = "Linked".into();
                } else {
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
        ui.set_symlinks_status_banner(format!("Whitelisted: {folder_path}.").into());
    }
}
