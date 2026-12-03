use std::fs::DirBuilder;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

/// The folder the records a Helper leaves for a later one are in.
pub(super) fn record_folder() -> PathBuf {
    PathBuf::from("/var/run/com.qoor.FortiVPNManager.Helper")
}

/// Makes `folder` for the records when nothing is there. A folder made here is for its owner alone
/// to use.
pub(super) fn make_record_folder(folder: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
