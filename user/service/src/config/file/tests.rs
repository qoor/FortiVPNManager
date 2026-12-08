use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};

use super::*;

/// An empty folder for one test, deleted when the test ends.
struct TestFolder(PathBuf);

impl TestFolder {
    fn new(test: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "fvm-user-service-test-file-{}-{test}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }
}

impl Deref for TestFolder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let deleted = fs::remove_dir_all(&self.0);
        if !std::thread::panicking() {
            deleted.unwrap();
        }
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_write_leaves_no_temporary_file() {
    let root = TestFolder::new("no-temporary");
    let path = root.join("config.yaml");

    write_atomically(&path, b"first").unwrap();
    write_atomically(&path, b"second").unwrap();

    assert_eq!(read(&path).unwrap().unwrap().bytes, b"second");
    assert_eq!(names(&root), ["config.yaml"]);
}

#[test]
fn a_write_makes_the_missing_folders() {
    let root = TestFolder::new("folders");
    let path = root
        .join("made")
        .join("FortiVPNManager")
        .join("config.yaml");

    write_atomically(&path, b"written").unwrap();

    assert_eq!(fs::read(&path).unwrap(), b"written");
}

#[test]
fn a_path_that_is_not_a_regular_file_is_neither_read_nor_written() {
    let root = TestFolder::new("not-regular");
    let path = root.join("config.yaml");
    fs::create_dir(&path).unwrap();

    assert!(matches!(read(&path), Err(FileError::NotRegularFile)));
    assert_eq!(
        write_atomically(&path, b"written"),
        Err(FileError::NotRegularFile)
    );
    assert!(path.is_dir());
    assert_eq!(names(&root), ["config.yaml"]);
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_to_nothing_is_neither_read_nor_written() {
    let root = TestFolder::new("dangling");
    let path = root.join("config.yaml");
    std::os::unix::fs::symlink(root.join("missing.yaml"), &path).unwrap();

    assert!(matches!(read(&path), Err(FileError::DanglingSymlink)));
    assert_eq!(
        write_atomically(&path, b"written"),
        Err(FileError::DanglingSymlink)
    );
    assert!(!root.join("missing.yaml").exists());
    assert_eq!(names(&root), ["config.yaml"]);
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_stays_one_and_the_file_it_leads_to_is_replaced() {
    let root = TestFolder::new("symlink");
    let dotfiles = root.join("dotfiles");
    let folder = root.join("FortiVPNManager");
    fs::create_dir_all(&dotfiles).unwrap();
    fs::create_dir_all(&folder).unwrap();
    let real = dotfiles.join("fortivpn.yaml");
    let path = folder.join("config.yaml");
    fs::write(&real, b"first").unwrap();
    std::os::unix::fs::symlink(&real, &path).unwrap();

    write_atomically(&path, b"second").unwrap();

    assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
    assert_eq!(fs::read(&real).unwrap(), b"second");
    assert_eq!(read(&path).unwrap().unwrap().bytes, b"second");
    assert_eq!(names(&dotfiles), ["fortivpn.yaml"]);
    assert_eq!(names(&folder), ["config.yaml"]);
}

#[cfg(target_os = "macos")]
#[test]
fn a_written_file_and_a_made_folder_are_for_their_owner_alone() {
    use std::os::unix::fs::PermissionsExt;

    let root = TestFolder::new("private");
    let folder = root.join("FortiVPNManager");
    let path = folder.join("config.yaml");

    write_atomically(&path, b"written").unwrap();

    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode(&folder), 0o700);
    assert_eq!(mode(&path), 0o600);
    assert_eq!(read(&path).unwrap().unwrap().loose_mode, None);
}

#[cfg(target_os = "macos")]
#[test]
fn loose_permissions_are_read_until_the_file_is_written() {
    use std::os::unix::fs::PermissionsExt;

    let root = TestFolder::new("loose");
    let path = root.join("config.yaml");
    fs::write(&path, b"first").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

    assert_eq!(read(&path).unwrap().unwrap().loose_mode, Some(0o644));

    write_atomically(&path, b"second").unwrap();

    assert_eq!(read(&path).unwrap().unwrap().loose_mode, None);
}
