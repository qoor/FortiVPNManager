use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process;

use super::*;

#[test]
fn an_update_records_folder_made_here_may_be_read_by_every_user() {
    let folder =
        std::env::temp_dir().join(format!("fvm-system-service-test-update-{}", process::id()));
    let _ = fs::remove_dir_all(&folder);

    make_update_folder(&folder).unwrap();
    let mode = fs::metadata(&folder).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);

    fs::write(folder.join("kept"), b"").unwrap();
    make_update_folder(&folder).unwrap();
    assert!(folder.join("kept").exists());

    fs::remove_dir_all(&folder).unwrap();
}
