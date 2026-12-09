use super::*;
use crate::db::watch_mode;
use crate::fs::read_junction_target;
use tempfile::tempdir;

fn setup_root(db: &Db, root_dir: &Path) -> i64 {
    db.add_watch_root(&root_dir.to_string_lossy(), watch_mode::MANUAL)
        .unwrap()
}

#[test]
fn match_rule_respects_priority_and_skips_disabled() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let root = tmp.path().join("WatchRoot");
    let root_id = setup_root(&db, &root);

    let target = tmp.path().join("Store");
    let disabled_id = db
        .add_sort_rule(
            "DisabledTop",
            root_id,
            1,
            match_kind::FOLDER_NAME_GLOB,
            "*cache*",
            &target.to_string_lossy(),
            action_kind::MOVE_AND_LINK,
        )
        .unwrap();
    db.set_sort_rule_enabled(disabled_id, false).unwrap();

    let low_prio_id = db
        .add_sort_rule(
            "LowPrio",
            root_id,
            50,
            match_kind::FOLDER_NAME_GLOB,
            "*",
            &target.to_string_lossy(),
            action_kind::MOVE_ONLY,
        )
        .unwrap();
    let high_prio_id = db
        .add_sort_rule(
            "HighPrio",
            root_id,
            10,
            match_kind::FOLDER_NAME_GLOB,
            "*cache*",
            &target.to_string_lossy(),
            action_kind::MOVE_AND_LINK,
        )
        .unwrap();

    let matched = match_rule(&db, root_id, &root.join("ShaderCache"), 0)
        .unwrap()
        .unwrap();
    assert_eq!(matched.id, high_prio_id);
    assert_ne!(matched.id, disabled_id);
    assert_ne!(matched.id, low_prio_id);
}

#[test]
fn match_rule_glob_is_case_insensitive_with_star_and_question() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let root = tmp.path().join("WatchRoot");
    let root_id = setup_root(&db, &root);
    let target = tmp.path().join("Store");

    db.add_sort_rule(
        "AppSlot",
        root_id,
        10,
        match_kind::FOLDER_NAME_GLOB,
        "app_?",
        &target.to_string_lossy(),
        action_kind::MOVE_AND_LINK,
    )
    .unwrap();
    db.add_sort_rule(
        "CacheGlob",
        root_id,
        20,
        match_kind::FOLDER_NAME_GLOB,
        "*CACHE*",
        &target.to_string_lossy(),
        action_kind::MOVE_AND_LINK,
    )
    .unwrap();

    assert_eq!(
        match_rule(&db, root_id, &root.join("APP_7"), 0)
            .unwrap()
            .unwrap()
            .name,
        "AppSlot"
    );
    assert_eq!(
        match_rule(&db, root_id, &root.join("my_cache_dir"), 0)
            .unwrap()
            .unwrap()
            .name,
        "CacheGlob"
    );
    assert!(match_rule(&db, root_id, &root.join("app_12"), 0)
        .unwrap()
        .is_none());
}

#[test]
fn match_rule_file_ext_matches_case_insensitively() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let root = tmp.path().join("WatchRoot");
    let root_id = setup_root(&db, &root);
    let target = tmp.path().join("Logs");

    db.add_sort_rule(
        "Logs",
        root_id,
        10,
        match_kind::FILE_EXT,
        "*.log",
        &target.to_string_lossy(),
        action_kind::MOVE_ONLY,
    )
    .unwrap();
    db.add_sort_rule(
        "Dumps",
        root_id,
        20,
        match_kind::FILE_EXT,
        ".dmp",
        &target.to_string_lossy(),
        action_kind::MOVE_ONLY,
    )
    .unwrap();
    db.add_sort_rule(
        "Archives",
        root_id,
        30,
        match_kind::FILE_EXT,
        "zip",
        &target.to_string_lossy(),
        action_kind::MOVE_ONLY,
    )
    .unwrap();

    assert_eq!(
        match_rule(&db, root_id, &root.join("crash.LOG"), 0)
            .unwrap()
            .unwrap()
            .name,
        "Logs"
    );
    assert_eq!(
        match_rule(&db, root_id, &root.join("heap.Dmp"), 0)
            .unwrap()
            .unwrap()
            .name,
        "Dumps"
    );
    assert_eq!(
        match_rule(&db, root_id, &root.join("bundle.ZIP"), 0)
            .unwrap()
            .unwrap()
            .name,
        "Archives"
    );
    assert!(match_rule(&db, root_id, &root.join("readme.txt"), 0)
        .unwrap()
        .is_none());
}

#[test]
fn match_rule_size_gt_mb_checks_threshold() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let root = tmp.path().join("WatchRoot");
    let root_id = setup_root(&db, &root);
    let target = tmp.path().join("Big");

    db.add_sort_rule(
        "Large",
        root_id,
        10,
        match_kind::SIZE_GT_MB,
        "10",
        &target.to_string_lossy(),
        action_kind::MOVE_AND_LINK,
    )
    .unwrap();

    let exact_10_mb = 10 * 1024 * 1024;
    assert!(match_rule(&db, root_id, &root.join("App"), exact_10_mb)
        .unwrap()
        .is_none());
    assert_eq!(
        match_rule(&db, root_id, &root.join("App"), exact_10_mb + 1)
            .unwrap()
            .unwrap()
            .name,
        "Large"
    );
}

#[test]
fn match_rule_whitelist_overrides_matching_rule() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let root = tmp.path().join("WatchRoot");
    let root_id = setup_root(&db, &root);
    let target = tmp.path().join("Store");

    db.add_sort_rule(
        "AllCache",
        root_id,
        1,
        match_kind::FOLDER_NAME_GLOB,
        "*cache*",
        &target.to_string_lossy(),
        action_kind::MOVE_AND_LINK,
    )
    .unwrap();

    let protected_parent = root.join("Microsoft");
    let protected_child = protected_parent.join("EdgeCache");
    db.add_whitelist(&protected_parent.to_string_lossy(), true, "Protected")
        .unwrap();

    assert!(match_rule(&db, root_id, &protected_child, 999_999_999)
        .unwrap()
        .is_none());
}

#[test]
fn apply_rule_move_and_link_creates_junction_and_commits_tx() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let root = tmp.path().join("WatchRoot");
    let root_id = setup_root(&db, &root);
    let target = tmp.path().join("Store").join("Caches");

    let src = root.join("ShaderCache");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("shader.bin"), b"gpu-cache").unwrap();

    db.add_sort_rule(
        "CacheRule",
        root_id,
        10,
        match_kind::FOLDER_NAME_GLOB,
        "*cache*",
        &target.to_string_lossy(),
        action_kind::MOVE_AND_LINK,
    )
    .unwrap();

    let rule = match_rule(&db, root_id, &src, 9).unwrap().unwrap();
    let tx_id = apply_rule(&db, &src, &rule).unwrap();

    let dst = target.join("ShaderCache");
    assert_eq!(fs::read(dst.join("shader.bin")).unwrap(), b"gpu-cache");
    let meta = fs::symlink_metadata(&src).unwrap();
    assert_ne!(meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT, 0);
    let j_target = read_junction_target(&src).unwrap().unwrap();
    assert_eq!(
        fs::canonicalize(&j_target).unwrap(),
        fs::canonicalize(&dst).unwrap()
    );

    let last_tx = db.get_last_committed_tx().unwrap().unwrap();
    assert_eq!(last_tx.id, tx_id);
    assert_eq!(last_tx.kind, tx_kind::MOVE_AND_LINK);
    assert_eq!(last_tx.status, tx_status::COMMITTED);
}

#[test]
fn apply_rule_move_only_copies_verifies_and_removes_src_for_dir_and_file() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let root = tmp.path().join("WatchRoot");
    let root_id = setup_root(&db, &root);
    let target = tmp.path().join("Archive");

    // 1) Directory MoveOnly
    let src_dir = root.join("OldLogs");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(src_dir.join("app.log"), b"log-data").unwrap();

    db.add_sort_rule(
        "OldDir",
        root_id,
        10,
        match_kind::FOLDER_NAME_GLOB,
        "Old*",
        &target.to_string_lossy(),
        action_kind::MOVE_ONLY,
    )
    .unwrap();

    let dir_rule = match_rule(&db, root_id, &src_dir, 8).unwrap().unwrap();
    let tx_dir = apply_rule(&db, &src_dir, &dir_rule).unwrap();

    assert!(!src_dir.exists());
    assert_eq!(
        fs::read(target.join("OldLogs").join("app.log")).unwrap(),
        b"log-data"
    );

    let last_tx = db.get_last_committed_tx().unwrap().unwrap();
    assert_eq!(last_tx.id, tx_dir);
    assert_eq!(last_tx.kind, tx_kind::MOVE_ONLY);
    assert_eq!(last_tx.status, tx_status::COMMITTED);
    let ops = db.get_tx_ops(tx_dir).unwrap();
    assert_eq!(ops.len(), 3);
    assert!(ops.iter().all(|o| o.state == op_state::DONE));

    // 2) Single file MoveOnly
    let src_file = root.join("trace.log");
    fs::write(&src_file, b"single-file-log").unwrap();

    db.add_sort_rule(
        "LogFiles",
        root_id,
        20,
        match_kind::FILE_EXT,
        "log",
        &target.to_string_lossy(),
        action_kind::MOVE_ONLY,
    )
    .unwrap();

    let file_rule = match_rule(&db, root_id, &src_file, 15).unwrap().unwrap();
    let tx_file = apply_rule(&db, &src_file, &file_rule).unwrap();

    assert!(!src_file.exists());
    assert_eq!(
        fs::read(target.join("trace.log")).unwrap(),
        b"single-file-log"
    );
    let tx_file_rec = db.get_last_committed_tx().unwrap().unwrap();
    assert_eq!(tx_file_rec.id, tx_file);
    assert_eq!(tx_file_rec.kind, tx_kind::MOVE_ONLY);
}
