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
        "fvm-system-service-test-no-result-{}",
        process::id()
    ));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir(&folder).unwrap();
    let installer = folder.join("FortiVPNManager-99.0.0.pkg");
    fs::write(&installer, b"not a package").unwrap();
    fs::create_dir(folder.join("7.result.tmp")).unwrap();

    let installation = start_installer(&installer, &folder, 7).unwrap();
    assert!(wait_for_installation(installation).is_err());

    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_start_of_an_installation_is_recorded_in_place_of_the_records_before() {
    let folder =
        std::env::temp_dir().join(format!("fvm-system-service-test-records-{}", process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir(&folder).unwrap();
    for name in ["5.started", "5.result", "update.log"] {
        fs::write(folder.join(name), b"").unwrap();
    }

    let started = record_start(&folder, 6).unwrap();

    assert_eq!(started, folder.join("6.started"));
    let mut names: Vec<String> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["6.started", "update.log"]);
    assert!(record_start(&folder, 6).is_ok());

    fs::remove_dir_all(&folder).unwrap();
}
