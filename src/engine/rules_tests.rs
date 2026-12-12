use super::*;
use crate::db::watch_mode;
use crate::fs::read_junction_target;
use tempfile::tempdir;

fn setup_root(db: &Db, root_dir: &Path) -> i64 {
    db.add_watch_root(&root_dir.to_string_lossy(), watch_mode::MANUAL)
        .unwrap()
}

#[allow(clippy::too_many_arguments)]
fn add_root_rule(
    db: &Db,
    root_id: i64,
    name: &str,
    priority: i64,
    mk: i64,
    pattern: &str,
    target: &Path,
    ak: i64,
    enabled: bool,
) -> i64 {
    let rule_id = db
        .add_global_sort_rule(name, mk, pattern, &target.to_string_lossy(), ak)
        .unwrap();
    db.assign_rule_to_root(root_id, rule_id, enabled, priority)
        .unwrap();
    rule_id
}

#[test]
fn match_rule_respects_priority_and_skips_disabled() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let root = tmp.path().join("WatchRoot");
    let root_id = setup_root(&db, &root);

    let target = tmp.path().join("Store");
    let disabled_id = add_root_rule(
        &db,
        root_id,
        "DisabledTop",
        1,
        match_kind::FOLDER_NAME_GLOB,
        "*cache*",
        &target,
        action_kind::MOVE_AND_LINK,
        false,
    );

    let low_prio_id = add_root_rule(
        &db,
        root_id,
        "LowPrio",
        50,
        match_kind::FOLDER_NAME_GLOB,
        "*",
        &target,
        action_kind::MOVE_ONLY,
        true,
    );
    let high_prio_id = add_root_rule(
        &db,
        root_id,
        "HighPrio",
        10,
        match_kind::FOLDER_NAME_GLOB,
        "*cache*",
        &target,
        action_kind::MOVE_AND_LINK,
        true,
    );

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

    add_root_rule(
        &db,
        root_id,
        "AppSlot",
        10,
        match_kind::FOLDER_NAME_GLOB,
        "app_?",
        &target,
        action_kind::MOVE_AND_LINK,
        true,
    );
    add_root_rule(
        &db,
        root_id,
        "CacheGlob",
        20,
        match_kind::FOLDER_NAME_GLOB,
        "*CACHE*",
        &target,
        action_kind::MOVE_AND_LINK,
        true,
    );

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

    add_root_rule(
        &db,
        root_id,
        "Logs",
        10,
        match_kind::FILE_EXT,
        "*.log",
        &target,
        action_kind::MOVE_ONLY,
        true,
    );
    add_root_rule(
        &db,
        root_id,
        "Dumps",
        20,
        match_kind::FILE_EXT,
        ".dmp",
        &target,
        action_kind::MOVE_ONLY,
        true,
    );
    add_root_rule(
        &db,
        root_id,
        "Archives",
        30,
        match_kind::FILE_EXT,
        "zip",
        &target,
        action_kind::MOVE_ONLY,
        true,
    );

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

    add_root_rule(
        &db,
        root_id,
        "Large",
        10,
        match_kind::SIZE_GT_MB,
        "10",
        &target,
        action_kind::MOVE_AND_LINK,
        true,
    );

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
fn parse_size_pattern_supports_operators_and_units() {
    assert_eq!(
        parse_size_pattern("500").unwrap(),
        SizeCondition {
            op: SizeOp::Gt,
            bytes: 500 * 1024 * 1024,
        }
    );
    assert_eq!(
        parse_size_pattern(">= 250 mb").unwrap(),
        SizeCondition {
            op: SizeOp::Ge,
            bytes: 250 * 1024 * 1024,
        }
    );
    assert_eq!(
        parse_size_pattern("<100KB").unwrap(),
        SizeCondition {
            op: SizeOp::Lt,
            bytes: 100 * 1024,
        }
    );
    assert_eq!(
        parse_size_pattern("<=2GB").unwrap(),
        SizeCondition {
            op: SizeOp::Le,
            bytes: 2 * 1024 * 1024 * 1024,
        }
    );
    assert_eq!(
        parse_size_pattern("> 512 B").unwrap(),
        SizeCondition {
            op: SizeOp::Gt,
            bytes: 512,
        }
    );
    assert!(parse_size_pattern("").is_err());
    assert!(parse_size_pattern(">=MB").is_err());
    assert!(parse_size_pattern("500TB").is_err());
}

#[test]
fn match_rule_size_operators_and_units() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let root = tmp.path().join("WatchRoot");
    let root_id = setup_root(&db, &root);
    let target = tmp.path().join("Sorted");

    add_root_rule(
        &db,
        root_id,
        "TinyFiles",
        10,
        match_kind::SIZE_GT_MB,
        "<100KB",
        &target,
        action_kind::MOVE_ONLY,
        true,
    );
    add_root_rule(
        &db,
        root_id,
        "HalfGigPlus",
        20,
        match_kind::SIZE_GT_MB,
        ">=512MB",
        &target,
        action_kind::MOVE_AND_LINK,
        true,
    );
    add_root_rule(
        &db,
        root_id,
        "UpToOneGig",
        30,
        match_kind::SIZE_GT_MB,
        "<=1GB",
        &target,
        action_kind::MOVE_AND_LINK,
        true,
    );

    let kb100 = 100 * 1024;
    let mb512 = 512 * 1024 * 1024;
    let gb1 = 1024 * 1024 * 1024;

    assert_eq!(
        match_rule(&db, root_id, &root.join("Small"), kb100 - 1)
            .unwrap()
            .unwrap()
            .name,
        "TinyFiles"
    );
    assert_eq!(
        match_rule(&db, root_id, &root.join("BoundaryTiny"), kb100)
            .unwrap()
            .unwrap()
            .name,
        "UpToOneGig"
    );
    assert_eq!(
        match_rule(&db, root_id, &root.join("ExactHalfGig"), mb512)
            .unwrap()
            .unwrap()
            .name,
        "HalfGigPlus"
    );
    assert_eq!(
        match_rule(&db, root_id, &root.join("ExactOneGig"), gb1)
            .unwrap()
            .unwrap()
            .name,
        "HalfGigPlus"
    );
    assert_eq!(
        match_rule(&db, root_id, &root.join("Huge"), gb1 + 1)
            .unwrap()
            .unwrap()
            .name,
        "HalfGigPlus"
    );

    // Disable HalfGigPlus to verify UpToOneGig (<=1GB) does not match gb1 + 1.
    let rules = db.list_sort_rules_for_root(root_id).unwrap();
    let half_gig_id = rules.iter().find(|r| r.rule.name == "HalfGigPlus").unwrap().rule.id;
    db.set_root_rule_enabled(root_id, half_gig_id, false).unwrap();
    assert!(match_rule(&db, root_id, &root.join("Huge"), gb1 + 1)
        .unwrap()
        .is_none());
}

#[test]
fn match_rule_whitelist_overrides_matching_rule() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let root = tmp.path().join("WatchRoot");
    let root_id = setup_root(&db, &root);
    let target = tmp.path().join("Store");

    add_root_rule(
        &db,
        root_id,
        "AllCache",
        1,
        match_kind::FOLDER_NAME_GLOB,
        "*cache*",
        &target,
        action_kind::MOVE_AND_LINK,
        true,
    );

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

    add_root_rule(
        &db,
        root_id,
        "CacheRule",
        10,
        match_kind::FOLDER_NAME_GLOB,
        "*cache*",
        &target,
        action_kind::MOVE_AND_LINK,
        true,
    );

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

    add_root_rule(
        &db,
        root_id,
        "OldDir",
        10,
        match_kind::FOLDER_NAME_GLOB,
        "Old*",
        &target,
        action_kind::MOVE_ONLY,
        true,
    );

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

    add_root_rule(
        &db,
        root_id,
        "LogFiles",
        20,
        match_kind::FILE_EXT,
        "log",
        &target,
        action_kind::MOVE_ONLY,
        true,
    );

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

#[test]
fn shared_global_rule_respects_per_root_enabled_and_priority() {
    let tmp = tempdir().unwrap();
    let db = Db::open_in_memory().unwrap();
    let root_a_dir = tmp.path().join("RootA");
    let root_b_dir = tmp.path().join("RootB");
    let root_a = setup_root(&db, &root_a_dir);
    let root_b = setup_root(&db, &root_b_dir);
    let target_shared = tmp.path().join("SharedStore");
    let target_alt = tmp.path().join("AltStore");

    let shared_rule = db
        .add_global_sort_rule(
            "SharedCache",
            match_kind::FOLDER_NAME_GLOB,
            "*cache*",
            &target_shared.to_string_lossy(),
            action_kind::MOVE_AND_LINK,
        )
        .unwrap();
    let alt_rule = db
        .add_global_sort_rule(
            "AltAll",
            match_kind::FOLDER_NAME_GLOB,
            "*",
            &target_alt.to_string_lossy(),
            action_kind::MOVE_ONLY,
        )
        .unwrap();

    // On RootA: SharedCache is priority 10 (enabled), AltAll is priority 20 (enabled).
    db.assign_rule_to_root(root_a, shared_rule, true, 10).unwrap();
    db.assign_rule_to_root(root_a, alt_rule, true, 20).unwrap();

    // On RootB: SharedCache is disabled, AltAll is enabled.
    db.assign_rule_to_root(root_b, shared_rule, false, 10).unwrap();
    db.assign_rule_to_root(root_b, alt_rule, true, 20).unwrap();

    let m_a = match_rule(&db, root_a, &root_a_dir.join("ShaderCache"), 0)
        .unwrap()
        .unwrap();
    assert_eq!(m_a.id, shared_rule);

    let m_b = match_rule(&db, root_b, &root_b_dir.join("ShaderCache"), 0)
        .unwrap()
        .unwrap();
    assert_eq!(m_b.id, alt_rule);
}
