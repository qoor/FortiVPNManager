use std::env;
use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use super::Storage;
use crate::config::ConfigManager;

impl Storage for ConfigManager {
    fn config_path() -> PathBuf {
        let settings =
            env::var_os("APPDATA").expect("the system says where the user's settings are kept");
        PathBuf::from(settings)
            .join("FortiVPNManager")
            .join("config.yaml")
    }

    fn app_state_path() -> PathBuf {
        let data =
            env::var_os("LOCALAPPDATA").expect("the system says where the user's data is kept");
        PathBuf::from(data)
            .join("FortiVPNManager")
            .join("app_state.json")
    }

    fn old_config_path() -> Option<PathBuf> {
        let profile =
            env::var_os("USERPROFILE").expect("the system says where the user's profile is");
        Some(
            PathBuf::from(profile)
                .join(".config")
                .join("FortiVPNManager")
                .join("config.yaml"),
        )
    }

    fn create_folders(folder: &Path) -> io::Result<()> {
        fs::create_dir_all(folder)
    }

    fn create_private_file(path: &Path) -> io::Result<File> {
        File::create(path)
    }

    fn loose_permissions(_metadata: &Metadata) -> Option<u32> {
        None
    }
}
