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
