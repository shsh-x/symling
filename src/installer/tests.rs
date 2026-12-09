use super::*;
use crate::db::Db;
use std::fs;
use tempfile::tempdir;

#[test]
fn settings_save_and_load_install_watch_roots() {
    let db = Db::open_in_memory().expect("open in-memory db");

    // Unset -> falls back to Windows defaults.
    let defaults = default_install_watch_roots();
    assert!(!defaults.is_empty());
    assert_eq!(load_install_watch_roots(&db), defaults);

    // Save custom roots -> load returns exact saved list.
    let tmp = tempdir().expect("tempdir");
    let root_a = tmp.path().join("RootA");
    let root_b = tmp.path().join("RootB");
    let custom = vec![root_a.clone(), root_b.clone()];

    save_install_watch_roots(&db, &custom).expect("save roots");
    let loaded = load_install_watch_roots(&db);
    assert_eq!(loaded, custom);
}

#[test]
fn baseline_diff_detects_new_subdir_and_ignores_untouched() {
    let tmp = tempdir().expect("tempdir");
    let root_a = tmp.path().join("RootA");
    let missing_root = tmp.path().join("DoesNotExist");
    fs::create_dir_all(root_a.join("UntouchedApp")).expect("create untouched dir");
    fs::write(root_a.join("UntouchedApp").join("old.bin"), vec![1_u8; 16]).expect("write old file");

    let roots = vec![root_a.clone(), missing_root];
    let baseline = capture_baseline(&roots);

    // Create a new 1st-level subdir and a top-level file (file must be ignored).
    let new_dir = root_a.join("NewInstalledApp");
    fs::create_dir_all(&new_dir).expect("create new dir");
    fs::write(new_dir.join("payload.bin"), vec![7_u8; 42]).expect("write payload");
    fs::write(root_a.join("ignored_file.txt"), b"hello").expect("write top-level file");

    let mut detected = collect_new_or_changed(&roots, &baseline);
    assert_eq!(detected.len(), 1);

    let item = &detected[0];
    assert_eq!(item.name, "NewInstalledApp");
    assert_eq!(item.path, new_dir);
    assert_eq!(item.root, root_a);
    assert_eq!(item.size_bytes, 42);
    assert_eq!(item.file_count, 1);
    assert!(!item.is_reparse_point);
    assert!(!item.is_whitelisted);

    // Verify whitelist status helper.
    let db = Db::open_in_memory().expect("open in-memory db");
    db.add_whitelist(&new_dir.to_string_lossy(), true, "test")
        .expect("add whitelist");
    apply_whitelist_status(&db, &mut detected);
    assert!(detected[0].is_whitelisted);
}
