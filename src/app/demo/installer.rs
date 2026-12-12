use super::super::installer::{refresh_installer_root_counts, set_installer_watch_paths_model};
use crate::{AppWindow, FolderTreeItem, FolderTreeRootItem};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::path::PathBuf;
use std::rc::Rc;

pub(super) fn setup_demo_installer(ui: &AppWindow) {
    let demo_roots = vec![
        PathBuf::from("C:\\Users\\Administrator\\AppData\\Roaming"),
        PathBuf::from("C:\\Users\\Administrator\\AppData\\Local"),
        PathBuf::from("C:\\Users\\Administrator\\AppData\\LocalLow"),
        PathBuf::from("C:\\Users\\Administrator\\Documents"),
        PathBuf::from("C:\\ProgramData"),
        PathBuf::from("C:\\Users\\Administrator\\AppData\\Local\\Packages\\VeryLongEnterpriseVendorPackage_8wekyb3d8bbwe\\LocalCache\\Roaming"),
    ];
    let demo_detected = vec![
        FolderTreeItem {
            root_path: "C:\\Users\\Administrator\\AppData\\Local".into(),
            name: "CreativeSuite".into(),
            path: "C:\\Users\\Administrator\\AppData\\Local\\CreativeSuite".into(),
            target_path: "".into(),
            size_text: "3.4 GB".into(),
            status_text: "Normal".into(),
            is_linked: false,
            is_managed_link: false,
            is_whitelisted: false,
            is_locked: false,
        },
        FolderTreeItem {
            root_path: "C:\\ProgramData".into(),
            name: "CreativeSuite\\Plug-ins\\VeryLongAssetCacheDirectoryName_2026".into(),
            path: "C:\\ProgramData\\CreativeSuite\\Plug-ins\\VeryLongAssetCacheDirectoryName_2026".into(),
            target_path: "".into(),
            size_text: "820.5 MB".into(),
            status_text: "Normal".into(),
            is_linked: false,
            is_managed_link: false,
            is_whitelisted: false,
            is_locked: false,
        },
        FolderTreeItem {
            root_path: "C:\\Users\\Administrator\\AppData\\Roaming".into(),
            name: "CreativeSuiteLicensing".into(),
            path: "C:\\Users\\Administrator\\AppData\\Roaming\\CreativeSuiteLicensing".into(),
            target_path: "".into(),
            size_text: "4.2 MB".into(),
            status_text: "Whitelisted".into(),
            is_linked: false,
            is_managed_link: false,
            is_whitelisted: true,
            is_locked: false,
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
        let updated: Vec<FolderTreeRootItem> = (0..model.row_count())
            .filter_map(|i| model.row_data(i))
            .enumerate()
            .map(|(i, mut r)| {
                if i == target_idx && r.folder_count == 0 {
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
