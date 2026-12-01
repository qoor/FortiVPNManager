use std::fs;
use std::process;

use super::*;

#[test]
fn the_result_of_an_installation_is_written_when_the_installer_ends() {
    let folder = std::env::temp_dir().join(format!("fvm-os-api-test-installer {}", process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir(&folder).unwrap();
    let installer = folder.join("FortiVPNManager-99.0.0.pkg");
    fs::write(&installer, b"not a package").unwrap();

    let installation = start_installation(&installer, &folder, 7).unwrap();
    assert_eq!(installation.process(), None);
    assert_eq!(installation.wait().unwrap(), None);

    let result = fs::read_to_string(folder.join("7.result")).unwrap();
    assert_eq!(result, r#"{"installID":7,"exitCode":1}"#);
    assert!(!folder.join("7.result.tmp").exists());

    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn an_installation_whose_result_cannot_be_written_ends_with_an_error() {
    let folder = std::env::temp_dir().join(format!("fvm-os-api-test-no-records-{}", process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir(&folder).unwrap();
    let installer = folder.join("FortiVPNManager-99.0.0.pkg");
    fs::write(&installer, b"not a package").unwrap();

    let installation = start_installation(&installer, &folder.join("missing"), 7).unwrap();
    assert!(installation.wait().is_err());

    fs::remove_dir_all(&folder).unwrap();
}
