use crate::fs::scan::scan_dir;
use std::fs::{self, File};
use std::io::Write;
use tempfile::tempdir;

#[test]
fn scan_dir_counts_sizes_and_files_only_for_subdirs() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    // Top-level file should be ignored by 1st-level folder scan.
    File::create(root.join("top_file.txt"))
        .unwrap()
        .write_all(b"ignored")
        .unwrap();

    // Empty subdir.
    fs::create_dir(root.join("EmptyDir")).unwrap();

    // Subdir with nested files.
    let app_a = root.join("AppA");
    fs::create_dir_all(app_a.join("cache")).unwrap();
    File::create(app_a.join("data.bin"))
        .unwrap()
        .write_all(&[1u8; 100])
        .unwrap();
    File::create(app_a.join("cache").join("c.bin"))
        .unwrap()
        .write_all(&[2u8; 250])
        .unwrap();

    let res = scan_dir(root).unwrap();
    assert_eq!(res.len(), 2);

    assert_eq!(res[0].name, "AppA");
    assert_eq!(res[0].size_bytes, 350);
    assert_eq!(res[0].file_count, 2);
    assert!(!res[0].is_reparse_point);
    assert_eq!(res[0].target_path, None);

    assert_eq!(res[1].name, "EmptyDir");
    assert_eq!(res[1].size_bytes, 0);
    assert_eq!(res[1].file_count, 0);
    assert!(!res[1].is_reparse_point);
    assert_eq!(res[1].target_path, None);
}

#[test]
fn scan_dir_detects_junction_reparse_point() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("root");
    let target = tmp.path().join("target");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&target).unwrap();

    File::create(target.join("payload.dat"))
        .unwrap()
        .write_all(&[9u8; 512])
        .unwrap();

    let link = root.join("LinkedApp");
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "mklink /J failed: {}",
        String::from_utf8_lossy(&status.stderr)
    );

    let res = scan_dir(&root).unwrap();
    assert_eq!(res.len(), 1);
    assert_eq!(res[0].name, "LinkedApp");
    assert!(res[0].is_reparse_point);
    assert_eq!(res[0].size_bytes, 0);
    assert_eq!(res[0].file_count, 0);
    assert!(res[0].target_path.is_some());
}
