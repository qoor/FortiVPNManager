use std::fs;
use std::process;

use super::*;

#[test]
fn the_result_of_an_installation_is_written_when_the_installer_ends() {
    let folder = std::env::temp_dir().join(format!(
        "fvm-system-service-test-installer {}",
        process::id()
    ));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir(&folder).unwrap();
    let installer = folder.join("FortiVPNManager-99.0.0.pkg");
    fs::write(&installer, b"not a package").unwrap();

    let installation = start_installer(&installer, &folder, 7).unwrap();
    assert_eq!(installer_process(&installation), None);
    assert_eq!(wait_for_installation(installation).unwrap(), None);

    let result = fs::read_to_string(folder.join("7.result")).unwrap();
    assert_eq!(result, r#"{"installID":7,"exitCode":1}"#);
    assert!(!folder.join("7.result.tmp").exists());

    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn an_installation_whose_result_cannot_be_written_ends_with_an_error() {
    let folder = std::env::temp_dir().join(format!(
        "fvm-system-service-test-no-records-{}",
        process::id()
    ));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir(&folder).unwrap();
    let installer = folder.join("FortiVPNManager-99.0.0.pkg");
    fs::write(&installer, b"not a package").unwrap();

    let installation = start_installer(&installer, &folder.join("missing"), 7).unwrap();
    assert!(wait_for_installation(installation).is_err());

    fs::remove_dir_all(&folder).unwrap();
}
