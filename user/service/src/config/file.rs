use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use fvm_user_protocol::ui::{FileError, OsError};

use super::ConfigManager;
use super::storage::Storage;

/// What a file that is there holds.
pub(super) struct FileContent {
    pub bytes: Vec<u8>,
    /// The file's permission bits when they are looser than the app's own files have.
    pub loose_mode: Option<u32>,
}

/// What the file system shows around config.yaml, which decides what is watched. Each path has
/// every symbolic link on the way followed.
pub(super) struct PathFacts {
    /// config.yaml's folder, when it is there.
    pub folder: Option<PathBuf>,
    /// The parent of config.yaml's folder, when it is there.
    pub parent: Option<PathBuf>,
    /// The file config.yaml is, or leads to as a symbolic link; none when there is no such file.
    pub file: Option<PathBuf>,
}

/// Reads the file at `path`, following a symbolic link. None when there is no file.
///
/// # Errors
///
/// Returns that the path leads to something other than a regular file, or is a symbolic link to
/// nothing, or the OS's error.
pub(super) fn read(path: &Path) -> Result<Option<FileContent>, FileError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if is_missing(&error) => {
            return match fs::symlink_metadata(path) {
                Ok(link) if link.file_type().is_symlink() => Err(FileError::DanglingSymlink),
                _ => Ok(None),
            };
        }
        Err(error) => return Err(os_error(&error)),
    };
    if !metadata.is_file() {
        return Err(FileError::NotRegularFile);
    }
    let bytes = fs::read(path).map_err(|error| os_error(&error))?;
    Ok(Some(FileContent {
        bytes,
        loose_mode: ConfigManager::loose_permissions(&metadata),
    }))
}

/// Replaces the file at `path` with `bytes` in one step: a temporary file of a fixed name in the
/// folder of the file replaced is written, flushed to the disk and renamed over it. A symbolic
/// link stays one, and the file it leads to is replaced. Missing folders are made. The new file,
/// and a new folder, are the user's own.
///
/// # Errors
///
/// Returns that the path leads to something other than a regular file, or is a symbolic link to
/// nothing, or the OS's error. The temporary file is then deleted.
pub(super) fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), FileError> {
    let target = match fs::symlink_metadata(path) {
        Ok(link) => match fs::canonicalize(path) {
            Ok(target) => target,
            Err(error) if link.file_type().is_symlink() && is_missing(&error) => {
                return Err(FileError::DanglingSymlink);
            }
            Err(error) => return Err(os_error(&error)),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => path.to_path_buf(),
        Err(error) => return Err(os_error(&error)),
    };
    match fs::metadata(&target) {
        Ok(metadata) if !metadata.is_file() => return Err(FileError::NotRegularFile),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if let Some(folder) = target.parent() {
                ConfigManager::create_folders(folder).map_err(|error| os_error(&error))?;
            }
        }
        Err(error) => return Err(os_error(&error)),
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let temporary = target.with_file_name(name);
    let written = ConfigManager::create_private_file(&temporary).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &target)
    });
    if let Err(error) = written {
        let _ = fs::remove_file(&temporary);
        return Err(os_error(&error));
    }
    if let Some(folder) = target.parent()
        && let Ok(handle) = File::open(folder)
    {
        let _ = handle.sync_all();
    }
    Ok(())
}

/// What the file system shows around config.yaml at `path`.
pub(super) fn path_facts(path: &Path) -> PathFacts {
    let folder = path.parent();
    let parent = folder.and_then(Path::parent);
    PathFacts {
        folder: folder
            .and_then(|folder| fs::canonicalize(folder).ok())
            .filter(|folder| folder.is_dir()),
        parent: parent
            .and_then(|parent| fs::canonicalize(parent).ok())
            .filter(|parent| parent.is_dir()),
        file: fs::canonicalize(path).ok().filter(|file| file.is_file()),
    }
}

fn is_missing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

fn os_error(error: &io::Error) -> FileError {
    FileError::Os(OsError {
        code: error.raw_os_error().map(i64::from),
        text: error.to_string(),
    })
}

#[cfg(test)]
mod tests;
