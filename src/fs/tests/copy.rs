use crate::fs::copy::copy_dir_verified;
use std::fs::{self, File};
use std::io::{self, Write};
use tempfile::tempdir;

#[test]
fn copy_dir_verified_copies_nested_tree_byte_for_byte() {
    let tmp = tempdir().unwrap();
    let src = tmp.path().join("src_app");
    let dst = tmp.path().join("dst_app");

    fs::create_dir_all(src.join("a").join("b")).unwrap();
    fs::create_dir_all(src.join("empty_sub")).unwrap();

    File::create(src.join("root.bin"))
        .unwrap()
        .write_all(&[1u8; 128])
        .unwrap();
    File::create(src.join("a").join("mid.dat"))
        .unwrap()
        .write_all(&[2u8; 4096])
        .unwrap();
    File::create(src.join("a").join("b").join("leaf.txt"))
        .unwrap()
        .write_all(b"hello symling")
        .unwrap();

    copy_dir_verified(&src, &dst).unwrap();

    assert!(dst.join("empty_sub").is_dir());
    assert_eq!(fs::read(dst.join("root.bin")).unwrap(), vec![1u8; 128]);
    assert_eq!(fs::read(dst.join("a").join("mid.dat")).unwrap(), vec![2u8; 4096]);
    assert_eq!(
        fs::read(dst.join("a").join("b").join("leaf.txt")).unwrap(),
        b"hello symling"
    );
}

#[test]
fn copy_dir_verified_fails_when_dst_exists() {
    let tmp = tempdir().unwrap();
    let src = tmp.path().join("src");
    let dst = tmp.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();

    let err = copy_dir_verified(&src, &dst).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
}
