use crate::fs::locks::check_locks;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use tempfile::tempdir;

#[test]
fn check_locks_empty_dir_returns_empty() {
    let tmp = tempdir().unwrap();
    let locks = check_locks(tmp.path()).unwrap();
    assert!(locks.is_empty());
}

#[test]
fn check_locks_unlocked_file_returns_empty() {
    let tmp = tempdir().unwrap();
    let file_path = tmp.path().join("unlocked.txt");
    fs::write(&file_path, b"hello").unwrap();

    let locks = check_locks(tmp.path()).unwrap();
    assert!(locks.is_empty());
}

#[test]
fn check_locks_detects_exclusively_locked_file() {
    let tmp = tempdir().unwrap();
    let file_path = tmp.path().join("locked.dat");

    // Hold an exclusive handle (share_mode = 0) in the current test process.
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .share_mode(0)
        .open(&file_path)
        .unwrap();
    f.write_all(b"locked").unwrap();

    let locks = check_locks(tmp.path()).unwrap();
    assert!(
        !locks.is_empty(),
        "expected at least one locking process for exclusively opened file"
    );
}
