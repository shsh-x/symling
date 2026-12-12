use super::super::confirm::ConfirmState;
use crate::{AppWindow, SortRuleItem, WatchRootItem};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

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
        let mut seen = HashSet::new();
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

pub(super) fn setup_demo_watchers(ui: &AppWindow, confirm: ConfirmState) {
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
        ui.set_watchers_status_message(format!("Added watched folder: {path}.").into());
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
        let (Ok(g), Ok(mut a)) = (rules_up.lock(), assign_up.lock()) else {
            return;
        };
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
        let (Ok(g), Ok(mut a)) = (rules_down.lock(), assign_down.lock()) else {
            return;
        };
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
        let (Ok(g), Ok(mut a)) = (rules_toggle.lock(), assign_toggle.lock()) else {
            return;
        };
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
        ui.set_global_rules_dialog_builder_open(false);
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
            if match_idx == 2 {
                if let Err(err) = crate::engine::rules::parse_size_pattern(&pattern_str) {
                    ui.set_global_rules_dialog_error(err.into());
                    return;
                }
            }
            let (Ok(mut g), Ok(a)) = (rules_save.lock(), assign_save.lock()) else {
                return;
            };
            let match_kind_text = match match_idx {
                1 => "File Extension",
                2 => "Size",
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
            ui.set_global_rules_dialog_builder_open(false);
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
            ui.set_global_rules_dialog_error("Native folder picker is unavailable.".into());
        }
    });
}
