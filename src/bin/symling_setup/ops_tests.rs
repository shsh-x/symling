use super::*;

#[test]
fn resolve_install_dir_appends_symling_once() {
    assert_eq!(
        resolve_install_dir(r"C:\Users\Alice"),
        PathBuf::from(r"C:\Users\Alice\Symling")
    );
    assert_eq!(
        resolve_install_dir(r"C:\Users\Alice\"),
        PathBuf::from(r"C:\Users\Alice\Symling")
    );
    assert_eq!(
        resolve_install_dir(r"D:\Apps\Symling"),
        PathBuf::from(r"D:\Apps\Symling")
    );
    assert_eq!(
        resolve_install_dir(r"D:\Apps\symling\"),
        PathBuf::from(r"D:\Apps\symling")
    );
    assert!(resolve_install_dir("   ").as_os_str().is_empty());
}

#[test]
fn parent_for_existing_install_strips_symling_leaf() {
    assert_eq!(
        parent_for_existing_install(r"C:\Users\Alice\Symling"),
        r"C:\Users\Alice"
    );
    assert_eq!(
        parent_for_existing_install(r"D:\Tools\symling\"),
        r"D:\Tools"
    );
    assert_eq!(
        parent_for_existing_install(r"D:\CustomFolder"),
        r"D:\CustomFolder"
    );
}

#[test]
fn is_program_files_path_detects_standard_and_x86() {
    assert!(is_program_files_path(Path::new(r"C:\Program Files\Symling")));
    assert!(is_program_files_path(Path::new(
        r"C:\Program Files (x86)\Symling"
    )));
    assert!(is_program_files_path(Path::new(r"D:\Program Files\Apps")));
    assert!(!is_program_files_path(Path::new(r"C:\Users\Alice\Symling")));
}
