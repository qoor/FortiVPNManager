use std::env;
use std::fs::{DirBuilder, File, Metadata, OpenOptions, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::Storage;
use crate::config::ConfigManager;

impl Storage for ConfigManager {
    fn config_path() -> PathBuf {
        env::home_dir()
            .expect("the system says where the user's home folder is")
            .join(".config/FortiVPNManager/config.yaml")
    }

    fn app_state_path() -> PathBuf {
        env::home_dir()
            .expect("the system says where the user's home folder is")
            .join("Library/Application Support/FortiVPNManager/app_state.json")
    }

    fn old_config_path() -> Option<PathBuf> {
        None
    }

    fn create_folders(folder: &Path) -> io::Result<()> {
        DirBuilder::new().recursive(true).mode(0o700).create(folder)
    }

    fn create_private_file(path: &Path) -> io::Result<File> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.set_permissions(Permissions::from_mode(0o600))?;
        Ok(file)
    }

    fn loose_permissions(metadata: &Metadata) -> Option<u32> {
        let mode = metadata.permissions().mode() & 0o7777;
        (mode != 0o600).then_some(mode)
    }
}
