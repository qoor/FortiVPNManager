use std::{env, process};

use super::*;

fn test_folder(test: &str) -> PathBuf {
    let root = env::temp_dir().join(format!(
        "fvm-user-service-test-storage-{}-{test}",
        process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn a_config_at_the_old_location_is_moved_to_the_new_one() {
    let root = test_folder("move");
    let old = root
        .join(".config")
        .join("FortiVPNManager")
        .join("config.yaml");
    let new = root
        .join("AppData")
        .join("FortiVPNManager")
        .join("config.yaml");
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::write(&old, b"old").unwrap();

    assert!(matches!(
        move_from_old_location(&old, &new),
        OldLocation::Moved
    ));

    assert_eq!(fs::read(&new).unwrap(), b"old");
    assert!(!old.exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_config_at_the_new_location_leaves_the_old_one_alone() {
    let root = test_folder("kept");
    let old = root
        .join(".config")
        .join("FortiVPNManager")
        .join("config.yaml");
    let new = root
        .join("AppData")
        .join("FortiVPNManager")
        .join("config.yaml");
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::create_dir_all(new.parent().unwrap()).unwrap();
    fs::write(&old, b"old").unwrap();
    fs::write(&new, b"new").unwrap();

    assert!(matches!(
        move_from_old_location(&old, &new),
        OldLocation::Nothing
    ));

    assert_eq!(fs::read(&new).unwrap(), b"new");
    assert_eq!(fs::read(&old).unwrap(), b"old");
    fs::remove_dir_all(&root).unwrap();
}
