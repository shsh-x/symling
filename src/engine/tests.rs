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
