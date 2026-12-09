use crate::fs::junction::{create_junction, read_junction_target, remove_junction};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use tempfile::tempdir;

#[test]
fn junction_create_read_and_remove_preserves_target() {
    let tmp = tempdir().unwrap();
    let target = tmp.path().join("target_dir");
    let link = tmp.path().join("link_dir");
    fs::create_dir_all(target.join("nested")).unwrap();

    let payload = b"important appdata payload";
    File::create(target.join("nested").join("config.json"))
        .unwrap()
        .write_all(payload)
        .unwrap();

    create_junction(&link, &target).unwrap();

    // Read target back from reparse point.
    let resolved = read_junction_target(&link).unwrap().expect("expected junction target");
    assert_eq!(
        fs::canonicalize(&resolved).unwrap(),
        fs::canonicalize(&target).unwrap()
    );

    // Read file through the junction.
    let mut read_back = Vec::new();
    File::open(link.join("nested").join("config.json"))
        .unwrap()
        .read_to_end(&mut read_back)
        .unwrap();
    assert_eq!(read_back, payload);

    // Remove junction and verify target and its files remain intact.
    remove_junction(&link).unwrap();
    assert!(!link.exists());
    assert!(target.join("nested").join("config.json").exists());
    assert_eq!(
        fs::read(target.join("nested").join("config.json")).unwrap(),
        payload
    );
}

#[test]
fn read_and_remove_on_regular_dir_behave_safely() {
    let tmp = tempdir().unwrap();
    let regular = tmp.path().join("regular");
    fs::create_dir_all(&regular).unwrap();
    File::create(regular.join("keep.txt"))
        .unwrap()
        .write_all(b"keep")
        .unwrap();

    assert_eq!(read_junction_target(&regular).unwrap(), None);
    let err = remove_junction(&regular).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    assert!(regular.join("keep.txt").exists());
}
