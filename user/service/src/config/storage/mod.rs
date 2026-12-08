#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use super::ConfigManager;

/// What became of a config.yaml at the old location.
pub(super) enum OldLocation {
    /// There is none, or config.yaml is already at the new location and the old one is left
    /// alone.
    Nothing,
    /// It was moved to the new location.
    Moved,
    /// It stays at the old location `old`, as it could not be moved.
    MoveFailed { old: PathBuf, error: io::Error },
}

/// What the config manager asks of the OS about where its files are and who may read them.
pub(super) trait Storage {
    /// The path of config.yaml for the user who runs the app.
    ///
    /// # Panics
    ///
    /// Panics if the system does not say where the user's settings are kept.
    fn config_path() -> PathBuf;

    /// The path of `app_state.json` for the user who runs the app.
    ///
    /// # Panics
    ///
    /// Panics if the system does not say where the user's data is kept.
    fn app_state_path() -> PathBuf;

    /// The path older versions kept config.yaml at, when it is not `config_path`.
    ///
    /// # Panics
    ///
    /// Panics if the system does not say where the user's profile is.
    fn old_config_path() -> Option<PathBuf>;

    /// Makes `folder` and its missing parents, each new one the user's own.
    ///
    /// # Errors
    ///
    /// Returns the OS's error.
    fn create_folders(folder: &Path) -> io::Result<()>;

    /// Opens the file at `path` to be written from its start, making it when missing. The file is
    /// the user's own, also when it was there before.
    ///
    /// # Errors
    ///
    /// Returns the OS's error.
    fn create_private_file(path: &Path) -> io::Result<File>;

    /// The permission bits of a file with `metadata`, when they are looser than the app's own
    /// files have.
    fn loose_permissions(metadata: &Metadata) -> Option<u32>;
}

/// Moves config.yaml from `old`, the location older versions kept it at, to `config_path`, when
/// there is a file at `old` and none at `config_path`. The folder of `config_path` is made when
/// missing.
pub(super) fn move_from_old_location(old: &Path, config_path: &Path) -> OldLocation {
    if fs::symlink_metadata(config_path).is_ok() || fs::symlink_metadata(old).is_err() {
        return OldLocation::Nothing;
    }
    let moved = config_path
        .parent()
        .map_or(Ok(()), ConfigManager::create_folders)
        .and_then(|()| fs::rename(old, config_path));
    match moved {
        Ok(()) => OldLocation::Moved,
        Err(error) => OldLocation::MoveFailed {
            old: old.to_path_buf(),
            error,
        },
    }
}

#[cfg(test)]
mod tests;
