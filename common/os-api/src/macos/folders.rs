use std::fs::DirBuilder;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

/// The folder the Helper's log files are in.
#[must_use]
pub fn helper_logs() -> PathBuf {
    PathBuf::from("/Library/Logs/FortiVPNManager")
}

/// The folder the records a Helper leaves for a later one are in.
#[must_use]
pub fn helper_records() -> PathBuf {
    PathBuf::from("/var/run/com.qoor.FortiVPNManager.Helper")
}

/// Makes `folder` for the Helper's records when nothing is there. A folder made here is for its
/// owner alone to use.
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
