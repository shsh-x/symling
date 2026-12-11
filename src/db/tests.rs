use super::*;

#[test]
fn intern_path_is_idempotent_and_normalized() {
    let db = Db::open_in_memory().unwrap();
    let id1 = db.intern_path("C:/Users/Alice/AppData/Roaming/Foo/").unwrap();
    let id2 = db.intern_path(r"C:\Users\Alice\AppData\Roaming\Foo").unwrap();
    let id3 = db.intern_path(r"C:\Users\Alice\AppData\Roaming\Bar").unwrap();

    assert_eq!(id1, id2);
    assert_ne!(id1, id3);
    assert_eq!(
        db.get_path(id1).unwrap().as_deref(),
        Some(r"C:\Users\Alice\AppData\Roaming\Foo")
    );
}

#[test]
fn whitelist_crud_and_recursive_matching() {
    let db = Db::open_in_memory().unwrap();

    let rec_path = r"C:\Users\Alice\AppData\Local\Microsoft";
    let exact_path = r"C:\Users\Alice\AppData\Roaming\ExactOnly";

    db.add_whitelist(rec_path, true, "System component").unwrap();
    db.add_whitelist(exact_path, false, "Exact folder only").unwrap();

    // Exact matches (case-insensitive on Windows)
    assert!(db.is_whitelisted(rec_path).unwrap());
    assert!(db.is_whitelisted(r"c:\users\alice\appdata\local\microsoft").unwrap());
    assert!(db.is_whitelisted(exact_path).unwrap());

    // Subpath under recursive entry -> protected
    assert!(db
        .is_whitelisted(r"C:\Users\Alice\AppData\Local\Microsoft\Edge\User Data")
        .unwrap());

    // Sibling prefix must NOT match ("MicrosoftEdge" != "Microsoft\...")
    assert!(!db
        .is_whitelisted(r"C:\Users\Alice\AppData\Local\MicrosoftEdge")
        .unwrap());

    // Subpath under non-recursive entry -> NOT protected
    assert!(!db
        .is_whitelisted(r"C:\Users\Alice\AppData\Roaming\ExactOnly\Sub")
        .unwrap());

    let entries = db.list_whitelist().unwrap();
    assert_eq!(entries.len(), 2);

    assert!(db.remove_whitelist(exact_path).unwrap());
    assert!(!db.remove_whitelist(exact_path).unwrap());
    assert!(!db.is_whitelisted(exact_path).unwrap());
}

#[test]
fn saga_journal_tx_and_ops_lifecycle() {
    let db = Db::open_in_memory().unwrap();
    let src_id = db.intern_path(r"C:\Users\Alice\AppData\Roaming\BigApp").unwrap();
    let dst_id = db.intern_path(r"D:\SymlingStore\BigApp").unwrap();

    assert!(db.get_last_committed_tx().unwrap().is_none());

    let tx1 = db.create_tx(tx_kind::MOVE_AND_LINK).unwrap();
    let op1 = db
        .add_op(tx1, 0, op_code::COPY_DIR, Some(src_id), Some(dst_id))
        .unwrap();
    let op2 = db
        .add_op(tx1, 1, op_code::CREATE_JUNCTION, Some(src_id), Some(dst_id))
        .unwrap();

    db.update_op_state(op1, op_state::DONE).unwrap();
    db.update_op_state(op2, op_state::DONE).unwrap();
    db.update_tx_status(tx1, tx_status::COMMITTED).unwrap();

    // Create a second pending tx that must not shadow the last committed tx.
    let tx2 = db.create_tx(tx_kind::MOVE_ONLY).unwrap();
    let _op3 = db
        .add_op(tx2, 0, op_code::COPY_DIR, Some(src_id), Some(dst_id))
        .unwrap();

    let last_committed = db.get_last_committed_tx().unwrap().unwrap();
    assert_eq!(last_committed.id, tx1);
    assert_eq!(last_committed.kind, tx_kind::MOVE_AND_LINK);
    assert_eq!(last_committed.status, tx_status::COMMITTED);

    let ops = db.get_tx_ops(tx1).unwrap();
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0].seq, 0);
    assert_eq!(ops[0].op, op_code::COPY_DIR);
    assert_eq!(ops[0].state, op_state::DONE);
    assert_eq!(ops[1].seq, 1);
    assert_eq!(ops[1].op, op_code::CREATE_JUNCTION);
    assert_eq!(ops[1].state, op_state::DONE);
}

#[test]
fn settings_get_and_set_roundtrip() {
    let db = Db::open_in_memory().unwrap();
    assert_eq!(db.get_setting("default_target_dir").unwrap(), None);

    db.set_setting("default_target_dir", r"D:\SymlingStore")
        .unwrap();
    assert_eq!(
        db.get_setting("default_target_dir").unwrap().as_deref(),
        Some(r"D:\SymlingStore")
    );

    db.set_setting("default_target_dir", r"E:\Archive")
        .unwrap();
    assert_eq!(
        db.get_setting("default_target_dir").unwrap().as_deref(),
        Some(r"E:\Archive")
    );
}

#[test]
fn watch_roots_crud_lifecycle() {
    let db = Db::open_in_memory().unwrap();

    let id1 = db
        .add_watch_root(r"C:\Users\Alice\Downloads", watch_mode::ACTIVE_WATCHER)
        .unwrap();
    let id2 = db
        .add_watch_root(r"C:\Users\Alice\AppData\Local", watch_mode::MANUAL)
        .unwrap();

    // Re-adding the same path (even with forward slashes) updates mode without duplicating.
    let id1_again = db
        .add_watch_root("C:/Users/Alice/Downloads/", watch_mode::MANUAL)
        .unwrap();
    assert_eq!(id1, id1_again);

    let roots = db.list_watch_roots().unwrap();
    assert_eq!(roots.len(), 2);
    assert_eq!(roots[0].id, id2);
    assert_eq!(roots[0].path, r"C:\Users\Alice\AppData\Local");
    assert!(roots[0].enabled);
    assert_eq!(roots[0].mode, watch_mode::MANUAL);

    assert_eq!(roots[1].id, id1);
    assert_eq!(roots[1].path, r"C:\Users\Alice\Downloads");
    assert!(roots[1].enabled);
    assert_eq!(roots[1].mode, watch_mode::MANUAL);

    db.set_watch_root_enabled(id1, false).unwrap();
    let roots = db.list_watch_roots().unwrap();
    let r1 = roots.iter().find(|r| r.id == id1).unwrap();
    assert!(!r1.enabled);

    assert!(db.remove_watch_root(id1).unwrap());
    assert!(!db.remove_watch_root(id1).unwrap());
    let roots = db.list_watch_roots().unwrap();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].id, id2);
}

#[test]
fn sort_rules_crud_priority_ordering_and_cascade() {
    let db = Db::open_in_memory().unwrap();

    let root_a = db
        .add_watch_root(r"C:\Users\Alice\Downloads", watch_mode::ACTIVE_WATCHER)
        .unwrap();
    let root_b = db
        .add_watch_root(r"C:\Users\Alice\AppData\Local", watch_mode::MANUAL)
        .unwrap();

    let r_low = db
        .add_global_sort_rule(
            "Large folders",
            match_kind::SIZE_GT_MB,
            "500",
            r"D:\SymlingStore\Large",
            action_kind::MOVE_AND_LINK,
        )
        .unwrap();
    let r_tie1 = db
        .add_global_sort_rule(
            "Logs",
            match_kind::FILE_EXT,
            "*.log",
            r"D:\SymlingStore\Logs",
            action_kind::MOVE_ONLY,
        )
        .unwrap();
    let r_high = db
        .add_global_sort_rule(
            "Caches",
            match_kind::FOLDER_NAME_GLOB,
            "Cache*",
            "D:/SymlingStore/Caches/",
            action_kind::MOVE_AND_LINK,
        )
        .unwrap();
    let r_tie2 = db
        .add_global_sort_rule(
            "Temp",
            match_kind::FOLDER_NAME_GLOB,
            "Temp*",
            r"D:\SymlingStore\Temp",
            action_kind::MOVE_ONLY,
        )
        .unwrap();
    let r_other = db
        .add_global_sort_rule(
            "Other root rule",
            match_kind::FOLDER_NAME_GLOB,
            "*",
            r"D:\SymlingStore\Other",
            action_kind::MOVE_AND_LINK,
        )
        .unwrap();

    db.assign_rule_to_root(root_a, r_low, true, 200).unwrap();
    db.assign_rule_to_root(root_a, r_tie1, true, 50).unwrap();
    db.assign_rule_to_root(root_a, r_high, true, 10).unwrap();
    db.assign_rule_to_root(root_a, r_tie2, true, 50).unwrap();
    db.assign_rule_to_root(root_b, r_other, true, 1).unwrap();
    // Global rules can be reused across multiple roots.
    db.assign_rule_to_root(root_b, r_high, false, 20).unwrap();

    let root_a_rules = db.list_sort_rules_for_root(root_a).unwrap();
    let ids: Vec<i64> = root_a_rules.iter().map(|r| r.rule.id).collect();
    assert_eq!(ids, vec![r_high, r_tie1, r_tie2, r_low]);
    assert_eq!(root_a_rules[0].rule.target_dir, r"D:\SymlingStore\Caches");
    assert!(root_a_rules.iter().all(|r| r.enabled));

    let all_rules = db.list_all_sort_rules().unwrap();
    assert_eq!(all_rules.len(), 5);

    // Update a global rule and verify it reflects in assigned roots.
    assert!(db
        .update_global_sort_rule(
            r_high,
            "Caches Updated",
            match_kind::FOLDER_NAME_GLOB,
            "*Cache*",
            r"D:\SymlingStore\CachesV2",
            action_kind::MOVE_ONLY,
        )
        .unwrap());
    let fetched = db.get_sort_rule(r_high).unwrap().unwrap();
    assert_eq!(fetched.name, "Caches Updated");
    assert_eq!(fetched.target_dir, r"D:\SymlingStore\CachesV2");

    db.set_root_rule_enabled(root_a, r_tie1, false).unwrap();
    let updated = db.list_sort_rules_for_root(root_a).unwrap();
    assert!(!updated.iter().find(|r| r.rule.id == r_tie1).unwrap().enabled);

    assert!(db.remove_sort_rule(r_low).unwrap());
    assert!(!db.remove_sort_rule(r_low).unwrap());
    assert_eq!(db.list_sort_rules_for_root(root_a).unwrap().len(), 3);

    // Deleting root_a cascades watch_root_rules for root_a, while keeping global sort_rules intact.
    assert!(db.remove_watch_root(root_a).unwrap());
    assert!(db.list_sort_rules_for_root(root_a).unwrap().is_empty());
    assert_eq!(db.list_all_sort_rules().unwrap().len(), 4);
    assert_eq!(db.list_sort_rules_for_root(root_b).unwrap().len(), 2);
}

#[test]
fn sort_rules_reorder_recomputes_conflict_free_priorities() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .add_watch_root(r"C:\Users\Alice\Downloads", watch_mode::MANUAL)
        .unwrap();

    let r1 = db
        .add_global_sort_rule("Rule 1", match_kind::FOLDER_NAME_GLOB, "A*", r"D:\Store\A", action_kind::MOVE_AND_LINK)
        .unwrap();
    let r2 = db
        .add_global_sort_rule("Rule 2", match_kind::FOLDER_NAME_GLOB, "B*", r"D:\Store\B", action_kind::MOVE_ONLY)
        .unwrap();
    let r3 = db
        .add_global_sort_rule("Rule 3", match_kind::FOLDER_NAME_GLOB, "C*", r"D:\Store\C", action_kind::MOVE_AND_LINK)
        .unwrap();

    // Intentionally assign duplicate priorities (100, 100, 100).
    db.assign_rule_to_root(root, r1, true, 100).unwrap();
    db.assign_rule_to_root(root, r2, true, 100).unwrap();
    db.assign_rule_to_root(root, r3, true, 100).unwrap();

    // Moving r1 up is a no-op.
    assert!(!db.reorder_root_sort_rule(root, r1, true).unwrap());
    // Move r3 up -> [r1, r3, r2] with priorities [10, 20, 30].
    assert!(db.reorder_root_sort_rule(root, r3, true).unwrap());
    let rules = db.list_sort_rules_for_root(root).unwrap();
    let ids: Vec<i64> = rules.iter().map(|r| r.rule.id).collect();
    let prios: Vec<i64> = rules.iter().map(|r| r.priority).collect();
    assert_eq!(ids, vec![r1, r3, r2]);
    assert_eq!(prios, vec![10, 20, 30]);

    // Move r1 down -> [r3, r1, r2] with priorities [10, 20, 30].
    assert!(db.reorder_root_sort_rule(root, r1, false).unwrap());
    let rules2 = db.list_sort_rules_for_root(root).unwrap();
    let ids2: Vec<i64> = rules2.iter().map(|r| r.rule.id).collect();
    assert_eq!(ids2, vec![r3, r1, r2]);
    assert_eq!(db.next_sort_rule_priority(root).unwrap(), 40);
}

#[test]
fn legacy_sort_rules_table_migrates_to_global_and_join_table() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("legacy.db");

    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE paths (id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL);
             CREATE TABLE watch_roots (id INTEGER PRIMARY KEY AUTOINCREMENT, path_id INTEGER NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, mode INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, UNIQUE(path_id));
             CREATE TABLE sort_rules (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 name TEXT NOT NULL,
                 root_id INTEGER NOT NULL,
                 priority INTEGER NOT NULL DEFAULT 100,
                 match_kind INTEGER NOT NULL,
                 pattern TEXT NOT NULL,
                 target_dir TEXT NOT NULL,
                 action_kind INTEGER NOT NULL DEFAULT 0,
                 enabled INTEGER NOT NULL DEFAULT 1,
                 created_at INTEGER NOT NULL
             );
             INSERT INTO paths (id, path, created_at) VALUES (1, 'C:\\Downloads', 100);
             INSERT INTO watch_roots (id, path_id, enabled, mode, created_at) VALUES (1, 1, 1, 0, 100);
             INSERT INTO sort_rules (id, name, root_id, priority, match_kind, pattern, target_dir, action_kind, enabled, created_at)
             VALUES (7, 'Legacy ISOs', 1, 25, 1, 'iso', 'D:\\ISOs', 1, 1, 100);",
        )
        .unwrap();
    }

    let db = Db::open(&db_path).unwrap();
    let global = db.list_all_sort_rules().unwrap();
    assert_eq!(global.len(), 1);
    assert_eq!(global[0].id, 7);
    assert_eq!(global[0].name, "Legacy ISOs");

    let root_rules = db.list_sort_rules_for_root(1).unwrap();
    assert_eq!(root_rules.len(), 1);
    assert_eq!(root_rules[0].rule.id, 7);
    assert_eq!(root_rules[0].priority, 25);
    assert!(root_rules[0].enabled);
}

#[test]
fn custom_redirects_crud_roundtrip() {
    let db = Db::open_in_memory().unwrap();
    assert!(db.list_custom_redirects().unwrap().is_empty());

    let id1 = db
        .add_custom_redirect(r"C:\Games\LargeMod/", r"D:\SymlingStore\Games\LargeMod/")
        .unwrap();
    assert!(id1 > 0);

    let list = db.list_custom_redirects().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].src_path, r"C:\Games\LargeMod");
    assert_eq!(list[0].dst_path, r"D:\SymlingStore\Games\LargeMod");

    // Updating dst_path via upsert keeps the same row.
    let id1_again = db
        .add_custom_redirect(r"C:\Games\LargeMod", r"E:\Archive\LargeMod")
        .unwrap();
    assert_eq!(id1_again, id1);
    assert_eq!(
        db.list_custom_redirects().unwrap()[0].dst_path,
        r"E:\Archive\LargeMod"
    );

    assert!(db.remove_custom_redirect(r"C:\Games\LargeMod").unwrap());
    assert!(!db.remove_custom_redirect(r"C:\Games\LargeMod").unwrap());
    assert!(db.list_custom_redirects().unwrap().is_empty());
}

#[test]
fn ui_history_record_list_and_revert() {
    let db = Db::open_in_memory().unwrap();
    assert!(db.list_ui_history(10).unwrap().is_empty());

    let id1 = db
        .record_ui_history(
            ui_action_kind::ADD_WATCH_ROOT,
            r"Added watch root C:\Users\Alice\Downloads",
            r"C:\Users\Alice\Downloads/",
            "mode=1",
        )
        .unwrap();
    let id2 = db
        .record_ui_history(
            ui_action_kind::ADD_SORT_RULE,
            "Added sort rule: Installers",
            r"C:\Users\Alice\Downloads",
            "name=Installers",
        )
        .unwrap();

    let list = db.list_ui_history(10).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, id2);
    assert_eq!(list[1].id, id1);
    assert_eq!(list[1].target_path, r"C:\Users\Alice\Downloads");
    assert!(!list[0].reverted);

    db.mark_ui_history_reverted(id2, true).unwrap();
    let fetched = db.get_ui_history(id2).unwrap().unwrap();
    assert!(fetched.reverted);
}

#[test]
fn backup_export_json_roundtrip_all_categories() {
    use super::backup::{BackupData, BackupSelection};

    let db = Db::open_in_memory().unwrap();
    db.set_setting("default_target_dir", r"D:\SymlingStore").unwrap();
    db.set_setting("advanced_mode", "true").unwrap();

    let root_id = db.add_watch_root(r"C:\Users\Alice\Downloads", watch_mode::ACTIVE_WATCHER).unwrap();
    let rule_id = db
        .add_global_sort_rule(
            "Installers",
            match_kind::FILE_EXT,
            "exe",
            r"E:\Archive\Installers",
            action_kind::MOVE_ONLY,
        )
        .unwrap();
    db.assign_rule_to_root(root_id, rule_id, true, 10).unwrap();
    db.add_whitelist(r"C:\Users\Alice\AppData\Local\Microsoft", true, "System").unwrap();
    db.add_custom_redirect(r"C:\Games\ModPack", r"E:\SymlingStore\ModPack").unwrap();
    db.record_ui_history(
        ui_action_kind::ADD_WATCH_ROOT,
        "Added root",
        r"C:\Users\Alice\Downloads",
        "",
    )
    .unwrap();

    let tx_id = db.create_tx(tx_kind::MOVE_AND_LINK).unwrap();
    db.update_tx_status(tx_id, tx_status::COMMITTED).unwrap();

    let backup = db.export_backup(&BackupSelection::default()).unwrap();
    let json = backup.to_json();
    let parsed = BackupData::from_json(&json).unwrap();

    assert_eq!(parsed.version, 1);
    assert_eq!(parsed.settings.as_ref().unwrap().len(), 2);
    assert_eq!(parsed.watchers.as_ref().unwrap().len(), 1);
    assert_eq!(parsed.sort_rules.as_ref().unwrap().len(), 1);
    assert_eq!(parsed.sort_rules.as_ref().unwrap()[0].assignments.len(), 1);
    assert_eq!(parsed.whitelist.as_ref().unwrap().len(), 1);
    assert_eq!(parsed.custom_links.as_ref().unwrap().len(), 1);
    assert_eq!(parsed.history.as_ref().unwrap().txs.len(), 1);
    assert_eq!(parsed.history.as_ref().unwrap().ui_history.len(), 1);
}

#[test]
fn backup_selective_export_omits_unchecked() {
    use super::backup::{BackupData, BackupSelection};

    let db = Db::open_in_memory().unwrap();
    db.set_setting("app_theme", "dark").unwrap();
    db.add_watch_root(r"C:\Users\Alice\Downloads", watch_mode::MANUAL).unwrap();
    db.add_whitelist(r"C:\Users\Alice\AppData\Roaming\Safe", false, "").unwrap();

    let sel = BackupSelection {
        settings: true,
        watchers: false,
        sort_rules: false,
        whitelist: true,
        history: false,
        custom_links: false,
    };
    let backup = db.export_backup(&sel).unwrap();
    let json = backup.to_json();
    let parsed = BackupData::from_json(&json).unwrap();

    assert!(parsed.settings.is_some());
    assert!(parsed.whitelist.is_some());
    assert!(parsed.watchers.is_none());
    assert!(parsed.sort_rules.is_none());
    assert!(parsed.history.is_none());
    assert!(parsed.custom_links.is_none());
}

#[test]
fn backup_drive_validation_and_remap_apply() {
    use super::backup::{
        remap_drive_prefix, validate_backup_against_drives, BackupData, BackupSelection,
    };
    use std::collections::HashMap;

    let src_db = Db::open_in_memory().unwrap();
    src_db.set_setting("default_target_dir", r"E:\SymlingStore").unwrap();
    let root_id = src_db.add_watch_root(r"C:\Users\Alice\Downloads", watch_mode::ACTIVE_WATCHER).unwrap();
    let rule_id = src_db
        .add_global_sort_rule(
            "Archives",
            match_kind::FILE_EXT,
            "zip",
            r"E:\SymlingStore\Archives",
            action_kind::MOVE_AND_LINK,
        )
        .unwrap();
    src_db.assign_rule_to_root(root_id, rule_id, true, 5).unwrap();
    src_db.add_custom_redirect(r"C:\Games\Skyrim", r"E:\SymlingStore\Skyrim").unwrap();

    let backup = src_db.export_backup(&BackupSelection::default()).unwrap();
    let parsed = BackupData::from_json(&backup.to_json()).unwrap();
    let entries = parsed.collect_paths();

    let avail = vec!["C:".to_string(), "D:".to_string()];
    let validations = validate_backup_against_drives(&entries, &avail);
    let c_val = validations.iter().find(|v| v.source_drive == "C:").unwrap();
    let e_val = validations.iter().find(|v| v.source_drive == "E:").unwrap();
    assert!(c_val.drive_exists);
    assert_eq!(c_val.target_drive, "C:");
    assert!(!e_val.drive_exists);
    assert_eq!(e_val.target_drive, "");

    // Remap E: -> D:
    let mut path_map = HashMap::new();
    for e in &entries {
        if e.source_drive == "E:" {
            path_map.insert(
                e.original_path.clone(),
                remap_drive_prefix(&e.original_path, "E:", "D:"),
            );
        } else {
            path_map.insert(e.original_path.clone(), e.original_path.clone());
        }
    }

    let dst_db = Db::open_in_memory().unwrap();
    let summary = dst_db.apply_backup(&parsed, &path_map).unwrap();
    assert_eq!(summary.settings_restored, 1);
    assert_eq!(summary.watchers_restored, 1);
    assert_eq!(summary.sort_rules_restored, 1);
    assert_eq!(summary.custom_links_restored, 1);

    assert_eq!(
        dst_db.get_setting("default_target_dir").unwrap().as_deref(),
        Some(r"D:\SymlingStore")
    );
    let rules = dst_db.list_all_sort_rules().unwrap();
    assert_eq!(rules[0].target_dir, r"D:\SymlingStore\Archives");
    let links = dst_db.list_custom_redirects().unwrap();
    assert_eq!(links[0].dst_path, r"D:\SymlingStore\Skyrim");
}
