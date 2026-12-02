use std::env;
use std::fs::DirBuilder;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

/// The folder the Helper's log files are in.
#[must_use]
pub fn helper_logs() -> PathBuf {
    PathBuf::from("/Library/Logs/FortiVPNManager")
}

/// The folder the app's log files are in, for the user who runs it.
///
/// # Panics
///
/// Panics if the system does not say where the user's home folder is.
#[must_use]
pub fn app_logs() -> PathBuf {
    env::home_dir()
        .expect("the system says where the user's home folder is")
        .join("Library/Logs/FortiVPNManager")
}

/// The folder the records a Helper leaves for a later one are in.
#[must_use]
pub fn helper_records() -> PathBuf {
    PathBuf::from("/var/run/com.qoor.FortiVPNManager.Helper")
}

/// The folder the records of update installations are in, with the prepared update below it.
#[must_use]
pub fn update_records() -> PathBuf {
    PathBuf::from("/var/run/com.qoor.FortiVPNManager.Helper.update")
}

/// Makes `folder` for the records of update installations when nothing is there. Every user may
/// read a folder made here.
///
/// # Errors
///
/// Returns the error when the folder cannot be made.
pub fn make_update_records(folder: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o755).create(folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

/// Makes `folder` for files of the Helper's own when nothing is there, such as its records or the
/// prepared update. A folder made here is for its owner alone to use.
///
/// # Errors
///
/// Returns the error when the folder cannot be made.
pub fn make_records(folder: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
