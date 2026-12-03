use super::*;

#[test]
fn the_helper_records_are_under_the_data_of_programs() {
    let folder = record_folder();
    assert!(folder.ends_with("FortiVPNManager"));
    assert_eq!(
        folder.parent(),
        env::var_os("ProgramData")
            .as_deref()
            .map(std::path::Path::new)
    );
}

#[test]
fn a_records_folder_is_made_when_nothing_is_there() {
    let folder = env::temp_dir().join(format!(
        "fvm-system-service-test-records-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&folder);

    make_record_folder(&folder).unwrap();
    fs::write(folder.join("kept"), b"").unwrap();
    make_record_folder(&folder).unwrap();
    assert!(folder.join("kept").exists());

    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_records_folder_cannot_be_made_under_a_folder_that_is_not_there() {
    let folder = env::temp_dir()
        .join(format!(
            "fvm-system-service-test-no-folder-{}",
            std::process::id()
        ))
        .join("records");
    assert!(make_record_folder(&folder).is_err());
}
