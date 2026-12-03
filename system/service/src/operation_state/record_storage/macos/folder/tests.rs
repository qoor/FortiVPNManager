use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process;

use super::*;

#[test]
fn a_records_folder_made_here_is_for_its_owner_alone() {
    let folder =
        std::env::temp_dir().join(format!("fvm-system-service-test-records-{}", process::id()));
    let _ = fs::remove_dir_all(&folder);

    make_record_folder(&folder).unwrap();
    let mode = fs::metadata(&folder).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);

    fs::write(folder.join("kept"), b"").unwrap();
    make_record_folder(&folder).unwrap();
    assert!(folder.join("kept").exists());

    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_records_folder_cannot_be_made_under_a_folder_that_is_not_there() {
    let folder = std::env::temp_dir()
        .join(format!(
            "fvm-system-service-test-no-folder-{}",
            process::id()
        ))
        .join("records");
    assert!(make_record_folder(&folder).is_err());
}
