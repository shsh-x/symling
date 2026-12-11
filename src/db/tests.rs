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

    // Insert out of priority order, plus a priority tie (50) to verify id ASC tie-break.
    let r_low = db
        .add_sort_rule(
            "Large folders",
            root_a,
            200,
            match_kind::SIZE_GT_MB,
            "500",
            r"D:\SymlingStore\Large",
            action_kind::MOVE_AND_LINK,
        )
        .unwrap();
    let r_tie1 = db
        .add_sort_rule(
            "Logs",
            root_a,
            50,
            match_kind::FILE_EXT,
            "*.log",
            r"D:\SymlingStore\Logs",
            action_kind::MOVE_ONLY,
        )
        .unwrap();
    let r_high = db
        .add_sort_rule(
            "Caches",
            root_a,
            10,
            match_kind::FOLDER_NAME_GLOB,
            "Cache*",
            "D:/SymlingStore/Caches/",
            action_kind::MOVE_AND_LINK,
        )
        .unwrap();
    let r_tie2 = db
        .add_sort_rule(
            "Temp",
            root_a,
            50,
            match_kind::FOLDER_NAME_GLOB,
            "Temp*",
            r"D:\SymlingStore\Temp",
            action_kind::MOVE_ONLY,
        )
        .unwrap();
    let r_other = db
        .add_sort_rule(
            "Other root rule",
            root_b,
            1,
            match_kind::FOLDER_NAME_GLOB,
            "*",
            r"D:\SymlingStore\Other",
            action_kind::MOVE_AND_LINK,
        )
        .unwrap();

    let root_a_rules = db.list_sort_rules_for_root(root_a).unwrap();
    let ids: Vec<i64> = root_a_rules.iter().map(|r| r.id).collect();
    assert_eq!(ids, vec![r_high, r_tie1, r_tie2, r_low]);
    assert_eq!(root_a_rules[0].target_dir, r"D:\SymlingStore\Caches");
    assert!(root_a_rules.iter().all(|r| r.enabled));

    let all_rules = db.list_all_sort_rules().unwrap();
    assert_eq!(all_rules.len(), 5);

    db.set_sort_rule_enabled(r_tie1, false).unwrap();
    let updated = db.list_sort_rules_for_root(root_a).unwrap();
    assert!(!updated.iter().find(|r| r.id == r_tie1).unwrap().enabled);

    assert!(db.remove_sort_rule(r_low).unwrap());
    assert!(!db.remove_sort_rule(r_low).unwrap());
    assert_eq!(db.list_sort_rules_for_root(root_a).unwrap().len(), 3);

    // Deleting root_a must cascade and delete its remaining sort_rules, leaving root_b intact.
    assert!(db.remove_watch_root(root_a).unwrap());
    assert!(db.list_sort_rules_for_root(root_a).unwrap().is_empty());

    let remaining = db.list_all_sort_rules().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, r_other);
}

#[test]
fn sort_rules_reorder_recomputes_conflict_free_priorities() {
    let db = Db::open_in_memory().unwrap();
    let root = db
        .add_watch_root(r"C:\Users\Alice\Downloads", watch_mode::MANUAL)
        .unwrap();

    // Intentionally create rules with duplicate priorities (100, 100, 100).
    let r1 = db
        .add_sort_rule("Rule 1", root, 100, match_kind::FOLDER_NAME_GLOB, "A*", r"D:\Store\A", action_kind::MOVE_AND_LINK)
        .unwrap();
    let r2 = db
        .add_sort_rule("Rule 2", root, 100, match_kind::FOLDER_NAME_GLOB, "B*", r"D:\Store\B", action_kind::MOVE_ONLY)
        .unwrap();
    let r3 = db
        .add_sort_rule("Rule 3", root, 100, match_kind::FOLDER_NAME_GLOB, "C*", r"D:\Store\C", action_kind::MOVE_AND_LINK)
        .unwrap();

    // Moving r1 up is a no-op.
    assert!(!db.reorder_sort_rule(r1, true).unwrap());
    // Move r3 up -> [r1, r3, r2] with priorities [10, 20, 30].
    assert!(db.reorder_sort_rule(r3, true).unwrap());
    let rules = db.list_sort_rules_for_root(root).unwrap();
    let ids: Vec<i64> = rules.iter().map(|r| r.id).collect();
    let prios: Vec<i64> = rules.iter().map(|r| r.priority).collect();
    assert_eq!(ids, vec![r1, r3, r2]);
    assert_eq!(prios, vec![10, 20, 30]);

    // Move r1 down -> [r3, r1, r2] with priorities [10, 20, 30].
    assert!(db.reorder_sort_rule(r1, false).unwrap());
    let rules2 = db.list_sort_rules_for_root(root).unwrap();
    let ids2: Vec<i64> = rules2.iter().map(|r| r.id).collect();
    assert_eq!(ids2, vec![r3, r1, r2]);
    assert_eq!(db.next_sort_rule_priority(root).unwrap(), 40);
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
