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

#[test]
fn installer_command_construction_msi_vs_exe() {
    use std::ffi::OsStr;
    use std::path::Path;

    let msi_cmd = runner::build_installer_command(Path::new(r"C:\Temp\app.msi"));
    assert_eq!(msi_cmd.get_program(), OsStr::new("msiexec.exe"));
    let msi_args: Vec<&OsStr> = msi_cmd.get_args().collect();
    assert_eq!(msi_args, vec![OsStr::new("/i"), OsStr::new(r"C:\Temp\app.msi")]);

    let upper_msi_cmd = runner::build_installer_command(Path::new(r"C:\Temp\APP.MSI"));
    assert_eq!(upper_msi_cmd.get_program(), OsStr::new("msiexec.exe"));
    let upper_args: Vec<&OsStr> = upper_msi_cmd.get_args().collect();
    assert_eq!(upper_args, vec![OsStr::new("/i"), OsStr::new(r"C:\Temp\APP.MSI")]);

    let exe_cmd = runner::build_installer_command(Path::new(r"C:\Temp\setup.exe"));
    assert_eq!(exe_cmd.get_program(), OsStr::new(r"C:\Temp\setup.exe"));
    assert_eq!(exe_cmd.get_args().count(), 0);
}

#[test]
fn install_session_lifecycle_collects_after_exit_and_supports_early_finish() {
    use std::process::Command;
    use std::time::{Duration, Instant};

    let tmp = tempdir().expect("tempdir");
    let root_a = tmp.path().join("RootA");
    let missing_root = tmp.path().join("MissingRoot");
    fs::create_dir_all(root_a.join("ExistingApp")).expect("create existing dir");

    let roots = vec![root_a.clone(), missing_root];
    let db = Db::open_in_memory().expect("open in-memory db");

    // 1. Session with fast-exiting process (`cmd /c exit 0`).
    let child = Command::new("cmd.exe")
        .args(["/c", "exit", "0"])
        .spawn()
        .expect("spawn cmd exit 0");
    let mut session = InstallSession::with_child(child, roots.clone());

    let new_dir = root_a.join("InstalledApp");
    fs::create_dir_all(&new_dir).expect("create installed dir");
    fs::write(new_dir.join("app.bin"), vec![9_u8; 24]).expect("write payload");

    let deadline = Instant::now() + Duration::from_secs(3);
    while !session.has_exited() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(session.has_exited(), "expected child process to have exited");

    let detected = session.finish_and_collect(&db);
    assert_eq!(detected.len(), 1);
    assert_eq!(detected[0].name, "InstalledApp");
    assert_eq!(detected[0].size_bytes, 24);
    assert_eq!(detected[0].file_count, 1);

    // 2. Early manual finish while child is still running.
    use std::process::Stdio;
    let slow_child = Command::new("cmd.exe")
        .args(["/c", "ping", "-n", "10", "127.0.0.1"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn slow cmd");
    let early_dir = root_a.join("EarlyApp");
    let mut early_session = InstallSession::with_child(slow_child, roots);
    assert!(
        early_session.try_wait().expect("try_wait").is_none(),
        "expected slow child to still be running"
    );

    fs::create_dir_all(&early_dir).expect("create early dir");
    fs::write(early_dir.join("data.bin"), vec![3_u8; 10]).expect("write early payload");

    let early_detected = early_session.finish_and_collect(&db);
    assert_eq!(early_detected.len(), 1);
    assert_eq!(early_detected[0].name, "EarlyApp");
    assert_eq!(early_detected[0].size_bytes, 10);

    early_session.kill_child().expect("kill slow child");
}
