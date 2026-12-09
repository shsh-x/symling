use super::*;
use std::fs;
use std::thread;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn suppression_set_expires_after_ttl() {
    let sup = SuppressionSet::new(Duration::from_millis(80));
    let dir = tempdir().unwrap();
    let target = dir.path().join("MyApp");

    sup.suppress(&target);
    assert!(sup.is_suppressed(&target));
    assert!(sup.is_suppressed(target.join("nested").join("file.dat")));

    thread::sleep(Duration::from_millis(120));
    assert!(!sup.is_suppressed(&target));
    assert!(!sup.is_suppressed(target.join("nested").join("file.dat")));
}

#[test]
fn suppression_set_normalizes_case_and_separators() {
    let sup = SuppressionSet::new(Duration::from_secs(5));
    sup.suppress(r"C:\Temp\AppData\Local\DemoApp\");

    assert!(sup.is_suppressed(r"c:/temp/appdata/local/demoapp"));
    assert!(sup.is_suppressed(r"\\?\C:\Temp\AppData\Local\DemoApp\cache.bin"));
}

#[test]
fn debounced_watcher_emits_deduplicated_top_level_entry() {
    let root = tempdir().unwrap();
    let sup = SuppressionSet::default();
    let (_watcher, rx) = DebouncedWatcher::with_debounce(
        vec![root.path().to_path_buf()],
        Duration::from_millis(250),
        sup,
    )
    .unwrap();

    // Give ReadDirectoryChangesW a moment to arm on Windows.
    thread::sleep(Duration::from_millis(100));

    let app_dir = root.path().join("CoolApp");
    fs::create_dir_all(app_dir.join("sub")).unwrap();
    fs::write(app_dir.join("a.txt"), b"one").unwrap();
    fs::write(app_dir.join("sub").join("b.txt"), b"two").unwrap();

    let emitted = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(normalize_key(&emitted), normalize_key(&app_dir));

    // No duplicate emission for the same burst.
    assert!(rx.recv_timeout(Duration::from_millis(400)).is_err());
}

#[test]
fn debounced_watcher_ignores_suppressed_and_backup_paths() {
    let root = tempdir().unwrap();
    let sup = SuppressionSet::new(Duration::from_secs(5));

    let suppressed_dir = root.path().join("SuppressedApp");
    sup.suppress(&suppressed_dir);

    let (_watcher, rx) = DebouncedWatcher::with_debounce(
        vec![root.path().to_path_buf()],
        Duration::from_millis(200),
        sup,
    )
    .unwrap();

    thread::sleep(Duration::from_millis(100));

    // 1. Suppressed path -> must be ignored.
    fs::create_dir_all(&suppressed_dir).unwrap();
    fs::write(suppressed_dir.join("data.bin"), b"ignored").unwrap();

    // 2. Backup path -> must be ignored.
    let backup_dir = root.path().join("SomeApp.__symling_bak");
    fs::create_dir_all(&backup_dir).unwrap();
    fs::write(backup_dir.join("old.bin"), b"ignored").unwrap();

    // 3. Normal path -> must be emitted.
    let allowed_dir = root.path().join("AllowedApp");
    fs::create_dir_all(&allowed_dir).unwrap();
    fs::write(allowed_dir.join("ok.txt"), b"hello").unwrap();

    let emitted = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(normalize_key(&emitted), normalize_key(&allowed_dir));
    assert!(rx.recv_timeout(Duration::from_millis(400)).is_err());
}
