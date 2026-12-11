use super::*;
use crate::fs::read_junction_target;
use tempfile::tempdir;

fn seed_sample_dir(dir: &Path) {
    fs::create_dir_all(dir.join("nested")).unwrap();
    fs::write(dir.join("root.txt"), b"hello symling").unwrap();
    fs::write(dir.join("nested").join("data.bin"), vec![42u8; 256]).unwrap();
}

#[test]
fn move_and_link_then_undo_last_tx() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();

    let src = tmp.path().join("AppData").join("CoolApp");
    let dst = tmp.path().join("Store").join("CoolApp");
    seed_sample_dir(&src);

    let tx_id = execute_move_and_link(&db, &src, &dst).unwrap();

    // src is now an NTFS junction pointing to dst, and backup is gone.
    let src_meta = fs::symlink_metadata(&src).unwrap();
    assert_ne!(src_meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT, 0);
    let target = read_junction_target(&src).unwrap().unwrap();
    assert_eq!(
        fs::canonicalize(&target).unwrap(),
        fs::canonicalize(&dst).unwrap()
    );
    assert!(!backup_path_for(&src).exists());
    assert_eq!(fs::read(dst.join("root.txt")).unwrap(), b"hello symling");
    assert_eq!(
        fs::read(src.join("nested").join("data.bin")).unwrap(),
        vec![42u8; 256]
    );

    let last_tx = db.get_last_committed_tx().unwrap().unwrap();
    assert_eq!(last_tx.id, tx_id);
    assert_eq!(last_tx.status, tx_status::COMMITTED);
    assert!(db
        .get_tx_ops(tx_id)
        .unwrap()
        .iter()
        .all(|o| o.state == op_state::DONE));

    // Undo restores real directory at src and removes dst.
    undo_last_tx(&db).unwrap();

    let restored_meta = fs::symlink_metadata(&src).unwrap();
    assert_eq!(
        restored_meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT,
        0
    );
    assert!(!dst.exists());
    assert_eq!(fs::read(src.join("root.txt")).unwrap(), b"hello symling");
    assert_eq!(
        fs::read(src.join("nested").join("data.bin")).unwrap(),
        vec![42u8; 256]
    );
    assert!(db.get_last_committed_tx().unwrap().is_none());
}

#[test]
fn move_plan_rejects_whitelisted_path_and_recursive_child() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();

    let protected_root = tmp.path().join("AppData").join("Microsoft");
    let child = protected_root.join("Edge");
    seed_sample_dir(&child);

    db.add_whitelist(&protected_root.to_string_lossy(), true, "System")
        .unwrap();

    let dst = tmp.path().join("Store").join("Edge");
    let err = execute_move_and_link(&db, &child, &dst).unwrap_err();
    assert!(matches!(err, EngineError::Whitelisted(_)));
    assert!(!dst.exists());
}

#[test]
fn move_plan_rejects_existing_junction() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();

    let src = tmp.path().join("AppData").join("AlreadyLinked");
    let dst1 = tmp.path().join("Store").join("AlreadyLinked");
    let dst2 = tmp.path().join("Store").join("AlreadyLinked2");
    seed_sample_dir(&src);

    execute_move_and_link(&db, &src, &dst1).unwrap();
    let err = execute_move_and_link(&db, &src, &dst2).unwrap_err();
    assert!(matches!(err, EngineError::AlreadyReparsePoint(_)));
}

#[test]
fn junction_failure_rolls_back_backup_and_cleans_dst() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();

    let src = tmp.path().join("AppData").join("FailApp");
    let dst = tmp.path().join("Store").join("FailApp");
    seed_sample_dir(&src);

    let plan = MovePlan::prepare(&db, &src, &dst).unwrap();
    let err = execute_plan_with_junction_fn(&db, &plan, |_src, _dst| {
        Err(io::Error::new(io::ErrorKind::PermissionDenied, "simulated"))
    })
    .unwrap_err();

    assert!(matches!(err, EngineError::Io(_)));
    assert!(src.exists());
    assert_eq!(
        fs::symlink_metadata(&src).unwrap().file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT,
        0
    );
    assert_eq!(fs::read(src.join("root.txt")).unwrap(), b"hello symling");
    assert!(!dst.exists());
    assert!(!backup_path_for(&src).exists());
    assert!(db.get_last_committed_tx().unwrap().is_none());
}

#[test]
fn undo_tx_older_committed_when_multiple_exist() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();

    let src1 = tmp.path().join("AppData").join("OlderApp");
    let dst1 = tmp.path().join("Store").join("OlderApp");
    seed_sample_dir(&src1);

    let src2 = tmp.path().join("AppData").join("NewerApp");
    let dst2 = tmp.path().join("Store").join("NewerApp");
    seed_sample_dir(&src2);

    let tx1 = execute_move_and_link(&db, &src1, &dst1).unwrap();
    let tx2 = execute_move_and_link(&db, &src2, &dst2).unwrap();

    // Undo older tx1 while keeping newer tx2 intact.
    let undone = undo_tx(&db, tx1).unwrap();
    assert_eq!(undone, tx1);

    let meta1 = fs::symlink_metadata(&src1).unwrap();
    assert_eq!(meta1.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT, 0);
    assert!(!dst1.exists());
    assert_eq!(fs::read(src1.join("root.txt")).unwrap(), b"hello symling");
    assert_eq!(db.get_tx(tx1).unwrap().unwrap().status, tx_status::ROLLED_BACK);
    assert!(db
        .get_tx_ops(tx1)
        .unwrap()
        .iter()
        .all(|o| o.state == op_state::REVERTED));

    // Newer tx2 remains committed and linked.
    let meta2 = fs::symlink_metadata(&src2).unwrap();
    assert_ne!(meta2.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT, 0);
    assert!(dst2.exists());
    assert_eq!(db.get_last_committed_tx().unwrap().unwrap().id, tx2);
}

#[test]
fn undo_tx_rejects_already_rolled_back_and_missing_tx() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();

    assert!(matches!(undo_tx(&db, 9999), Err(EngineError::TxNotFound(9999))));

    let src = tmp.path().join("AppData").join("OnceApp");
    let dst = tmp.path().join("Store").join("OnceApp");
    seed_sample_dir(&src);

    let tx_id = execute_move_and_link(&db, &src, &dst).unwrap();
    undo_tx(&db, tx_id).unwrap();

    let err = undo_tx(&db, tx_id).unwrap_err();
    assert!(matches!(
        err,
        EngineError::TxNotCommitted {
            tx_id: id,
            status: tx_status::ROLLED_BACK
        } if id == tx_id
    ));
}

#[test]
fn undo_tx_rejects_conflicting_regular_folder_at_src() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();

    let src = tmp.path().join("AppData").join("ConflictApp");
    let dst = tmp.path().join("Store").join("ConflictApp");
    seed_sample_dir(&src);

    let tx_id = execute_move_and_link(&db, &src, &dst).unwrap();

    // User removes junction and creates a regular folder at src.
    remove_junction(&src).unwrap();
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("local_only.txt"), b"conflict").unwrap();

    let err = undo_tx(&db, tx_id).unwrap_err();
    assert!(matches!(err, EngineError::UndoConflict(_)));
    assert_eq!(fs::read(src.join("local_only.txt")).unwrap(), b"conflict");
    assert!(dst.exists());
    assert_eq!(db.get_tx(tx_id).unwrap().unwrap().status, tx_status::COMMITTED);
}

#[test]
fn restore_and_whitelist_via_committed_tx() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();

    let src = tmp.path().join("AppData").join("SmartApp");
    let dst = tmp.path().join("Store").join("SmartApp");
    seed_sample_dir(&src);

    let tx_id = execute_move_and_link(&db, &src, &dst).unwrap();
    assert_eq!(find_committed_tx_for_src(&db, &src).unwrap(), Some(tx_id));

    let restored_tx = restore_and_whitelist(&db, &src, "Smart whitelist").unwrap();
    assert_eq!(restored_tx, Some(tx_id));
    assert!(read_junction_target(&src).unwrap().is_none());
    assert!(!dst.exists());
    assert_eq!(fs::read(src.join("root.txt")).unwrap(), b"hello symling");
    assert!(db.is_whitelisted(&src.to_string_lossy()).unwrap());
    assert_eq!(
        db.get_tx(tx_id).unwrap().unwrap().status,
        tx_status::ROLLED_BACK
    );
}

#[test]
fn restore_and_whitelist_via_standalone_junction() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();

    let src = tmp.path().join("AppData").join("ExternalLink");
    let dst = tmp.path().join("Store").join("ExternalLink");
    seed_sample_dir(&dst);
    fs::create_dir_all(src.parent().unwrap()).unwrap();
    create_junction(&src, &dst).unwrap();

    assert_eq!(find_committed_tx_for_src(&db, &src).unwrap(), None);

    let restored_tx = restore_and_whitelist(&db, &src, "Smart whitelist").unwrap();
    assert_eq!(restored_tx, None);
    assert!(read_junction_target(&src).unwrap().is_none());
    assert!(!dst.exists());
    assert_eq!(fs::read(src.join("root.txt")).unwrap(), b"hello symling");
    assert!(db.is_whitelisted(&src.to_string_lossy()).unwrap());
}

#[test]
fn codependent_txs_detect_overlapping_paths_and_undo_newest_first() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();

    let src_a = tmp.path().join("src_a");
    let sub = src_a.join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("a.txt"), b"hello").unwrap();

    let dst_b = tmp.path().join("dst_b");
    let dst_c = tmp.path().join("dst_c");

    // tx1 moves src_a -> dst_b
    let tx1 = execute_move_and_link(&db, &src_a, &dst_b).unwrap();
    // tx2 moves dst_b\sub -> dst_c (overlaps with tx1's dst_b)
    let tx2 = execute_move_and_link(&db, &dst_b.join("sub"), &dst_c).unwrap();

    let plan = super::history::find_codependent_txs(&db, tx1).unwrap();
    let plan_ids: Vec<i64> = plan.iter().map(|t| t.id).collect();
    assert_eq!(plan_ids, vec![tx2, tx1]);

    super::history::undo_tx_plan(&db, &plan_ids).unwrap();
    assert!(src_a.join("sub").join("a.txt").exists());
    assert!(!dst_b.exists());
    assert!(!dst_c.exists());
}

#[test]
fn codependent_ui_history_watch_root_and_sort_rule() {
    use crate::db::{action_kind, match_kind, ui_action_kind, watch_mode};

    let db = Db::open_in_memory().unwrap();
    let root_path = r"C:\Users\Alice\Downloads";
    let root_id = db.add_watch_root(root_path, watch_mode::ACTIVE_WATCHER).unwrap();
    let h_root = db
        .record_ui_history(
            ui_action_kind::ADD_WATCH_ROOT,
            "Added watch root",
            root_path,
            "mode=1",
        )
        .unwrap();

    let rule_id = db
        .add_global_sort_rule(
            "Installers",
            match_kind::FILE_EXT,
            "*.exe",
            r"D:\Store\Installers",
            action_kind::MOVE_ONLY,
        )
        .unwrap();
    db.assign_rule_to_root(root_id, rule_id, true, 10).unwrap();
    let meta = super::history::encode_meta(&[
        ("rule_id", &rule_id.to_string()),
        ("name", "Installers"),
    ]);
    let h_rule = db
        .record_ui_history(
            ui_action_kind::ADD_SORT_RULE,
            "Added sort rule: Installers",
            root_path,
            &meta,
        )
        .unwrap();

    let plan = super::history::find_codependent_ui_history(&db, h_root).unwrap();
    let ids: Vec<i64> = plan.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![h_rule, h_root]);

    super::history::undo_ui_history_plan(&db, &ids).unwrap();
    assert!(db.list_watch_roots().unwrap().is_empty());
    assert!(db.list_all_sort_rules().unwrap().is_empty());
    assert!(db.get_ui_history(h_root).unwrap().unwrap().reverted);
    assert!(db.get_ui_history(h_rule).unwrap().unwrap().reverted);
}
