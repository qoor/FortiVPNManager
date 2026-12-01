use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process;

use super::*;

#[test]
fn a_records_folder_made_here_is_for_its_owner_alone() {
    let folder = std::env::temp_dir().join(format!("fvm-os-api-test-records-{}", process::id()));
    let _ = fs::remove_dir_all(&folder);

    make_records(&folder).unwrap();
    let mode = fs::metadata(&folder).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);

    fs::write(folder.join("kept"), b"").unwrap();
    make_records(&folder).unwrap();
    assert!(folder.join("kept").exists());

    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_records_folder_cannot_be_made_under_a_folder_that_is_not_there() {
    let folder = std::env::temp_dir()
        .join(format!("fvm-os-api-test-no-folder-{}", process::id()))
        .join("records");
    assert!(make_records(&folder).is_err());
}

#[test]
fn an_update_records_folder_made_here_may_be_read_by_every_user() {
    let folder = std::env::temp_dir().join(format!("fvm-os-api-test-update-{}", process::id()));
    let _ = fs::remove_dir_all(&folder);

    make_update_records(&folder).unwrap();
    let mode = fs::metadata(&folder).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);

    fs::write(folder.join("kept"), b"").unwrap();
    make_update_records(&folder).unwrap();
    assert!(folder.join("kept").exists());

    fs::remove_dir_all(&folder).unwrap();
}
