use super::super::confirm::ConfirmState;
use super::super::disks::drive_color_for_letter;
use crate::{AppWindow, DiskInfo, DriveSourceDot, HistoryTxItem, HistoryUiItem};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::rc::Rc;

pub(super) fn setup_demo_disks_and_history(ui: &AppWindow, confirm: ConfirmState) {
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
                label: "2 from C:".into(),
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
                label: "1 from C:".into(),
                color: drive_color_for_letter("C:"),
                tooltip: "1 folder moved from C:".into(),
            }]))),
        },
    ];
    ui.set_disks(ModelRc::from(Rc::new(VecModel::from(demo_disks))));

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
