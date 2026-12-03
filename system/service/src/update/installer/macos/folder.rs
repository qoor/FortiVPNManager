use std::fs::DirBuilder;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

/// The folder the records of update installations are in, with the prepared update below it.
pub(super) fn update_folder() -> PathBuf {
    PathBuf::from("/var/run/com.qoor.FortiVPNManager.Helper.update")
}

/// Makes `folder` for the records of update installations when nothing is there. Every user may
/// read a folder made here.
pub(super) fn make_update_folder(folder: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o755).create(folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

/// Makes `folder` for the prepared update when nothing is there. A folder made here is for its
/// owner alone to use.
pub(super) fn make_prepared_folder(folder: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
