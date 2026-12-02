use super::*;

#[test]
fn the_app_logs_are_under_the_data_of_the_user() {
    let folder = app_logs();
    assert!(folder.is_absolute());
    assert!(folder.ends_with(r"FortiVPNManager\Logs"));
    assert_eq!(
        folder.parent().and_then(|product| product.parent()),
        env::var_os("LOCALAPPDATA")
            .as_deref()
            .map(std::path::Path::new)
    );
}

#[test]
fn the_helper_logs_are_under_the_data_of_programs() {
    let folder = helper_logs();
    assert!(folder.is_absolute());
    assert!(folder.ends_with(r"FortiVPNManager\Logs"));
    assert_eq!(
        folder.parent().and_then(|product| product.parent()),
        env::var_os("ProgramData")
            .as_deref()
            .map(std::path::Path::new)
    );
}

#[test]
fn the_helper_records_are_under_the_data_of_programs() {
    let folder = helper_records();
    assert!(folder.ends_with("FortiVPNManager"));
    assert_eq!(
        folder.parent(),
        env::var_os("ProgramData")
            .as_deref()
            .map(std::path::Path::new)
    );
}

#[test]
fn the_update_records_are_in_the_programs_folder_of_the_product() {
    let folder = update_records();
    assert!(folder.ends_with(r"FortiVPNManager\AutoUpdate"));
    assert_eq!(
        folder.parent().and_then(|product| product.parent()),
        env::var_os("ProgramFiles")
            .as_deref()
            .map(std::path::Path::new)
    );
}

#[test]
fn a_records_folder_is_made_when_nothing_is_there() {
    let folder = env::temp_dir().join(format!("fvm-os-api-test-records-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);

    make_records(&folder).unwrap();
    fs::write(folder.join("kept"), b"").unwrap();
    make_records(&folder).unwrap();
    assert!(folder.join("kept").exists());

    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_records_folder_cannot_be_made_under_a_folder_that_is_not_there() {
    let folder = env::temp_dir()
        .join(format!("fvm-os-api-test-no-folder-{}", std::process::id()))
        .join("records");
    assert!(make_records(&folder).is_err());
}
