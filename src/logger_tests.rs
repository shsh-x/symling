use super::{write_line_to_path, MAX_LOG_BYTES};
use std::fs;
use std::io::Write;

#[test]
fn writes_formatted_log_lines() {
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("symling.log");

    write_line_to_path(&log_path, "INFO", "startup ok");
    write_line_to_path(&log_path, "WARN", "slow folder");
    write_line_to_path(&log_path, "ERROR", "scan failed");

    let content = fs::read_to_string(&log_path).unwrap();
    let lines: Vec<&str> = content.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].contains("[INFO] startup ok"));
    assert!(lines[1].contains("[WARN] slow folder"));
    assert!(lines[2].contains("[ERROR] scan failed"));
}

#[test]
fn rotates_log_when_exceeding_max_size() {
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("symling.log");

    {
        let mut f = fs::File::create(&log_path).unwrap();
        let big = vec![b'x'; MAX_LOG_BYTES as usize + 64];
        f.write_all(&big).unwrap();
    }

    write_line_to_path(&log_path, "INFO", "after rotation");

    let rotated = dir.path().join("symling.log.1");
    assert!(rotated.exists());
    let new_content = fs::read_to_string(&log_path).unwrap();
    assert!(new_content.contains("[INFO] after rotation"));
    assert!(new_content.len() < 1024);
}
