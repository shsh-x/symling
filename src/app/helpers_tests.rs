use super::{format_startup_command, resolve_db_path_in};
use rusqlite::Connection;
use std::fs;
use std::path::Path;

#[test]
fn resolve_db_path_defaults_to_exe_dir() {
    let tmp = tempfile::tempdir().unwrap();
    let exe_dir = tmp.path().join("bin");
    let local_app = tmp.path().join("local");
    fs::create_dir_all(&exe_dir).unwrap();
    fs::create_dir_all(&local_app).unwrap();

    let resolved = resolve_db_path_in(&exe_dir, Some(&local_app));
    assert_eq!(resolved, exe_dir.join("symling.db"));
    assert!(!resolved.exists());
}

#[test]
fn resolve_db_path_migrates_legacy_db_and_wal() {
    let tmp = tempfile::tempdir().unwrap();
    let exe_dir = tmp.path().join("portable");
    let local_app = tmp.path().join("local");
    let legacy_dir = local_app.join("Symling");
    fs::create_dir_all(&exe_dir).unwrap();
    fs::create_dir_all(&legacy_dir).unwrap();

    let legacy_db = legacy_dir.join("symling.db");
    {
        let conn = Connection::open(&legacy_db).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO settings (key, value) VALUES ('default_target_dir', 'E:\\Store');",
        )
        .unwrap();
    }

    // Simulate stale WAL/SHM files next to target before migration.
    fs::write(exe_dir.join("symling.db-wal"), b"stale").unwrap();
    fs::write(exe_dir.join("symling.db-shm"), b"stale").unwrap();

    let resolved = resolve_db_path_in(&exe_dir, Some(&local_app));
    assert_eq!(resolved, exe_dir.join("symling.db"));
    assert!(resolved.is_file());
    assert!(!exe_dir.join("symling.db-wal").exists());
    assert!(!exe_dir.join("symling.db-shm").exists());

    let migrated = Connection::open(&resolved).unwrap();
    let val: String = migrated
        .query_row(
            "SELECT value FROM settings WHERE key = 'default_target_dir'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(val, "E:\\Store");
}

#[test]
fn resolve_db_path_does_not_overwrite_existing_exe_db() {
    let tmp = tempfile::tempdir().unwrap();
    let exe_dir = tmp.path().join("portable");
    let local_app = tmp.path().join("local");
    let legacy_dir = local_app.join("Symling");
    fs::create_dir_all(&exe_dir).unwrap();
    fs::create_dir_all(&legacy_dir).unwrap();

    let target_db = exe_dir.join("symling.db");
    {
        let conn = Connection::open(&target_db).unwrap();
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO settings (key, value) VALUES ('marker', 'portable');",
        )
        .unwrap();
    }
    {
        let conn = Connection::open(legacy_dir.join("symling.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO settings (key, value) VALUES ('marker', 'legacy');",
        )
        .unwrap();
    }

    let resolved = resolve_db_path_in(&exe_dir, Some(&local_app));
    assert_eq!(resolved, target_db);

    let conn = Connection::open(&resolved).unwrap();
    let marker: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'marker'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(marker, "portable");
}

#[test]
fn format_startup_command_quotes_path_and_appends_minimized() {
    let exe = Path::new(r"C:\Program Files\Symling\symling.exe");
    assert_eq!(
        format_startup_command(exe, false),
        r#""C:\Program Files\Symling\symling.exe""#
    );
    assert_eq!(
        format_startup_command(exe, true),
        r#""C:\Program Files\Symling\symling.exe" --minimized"#
    );
}
