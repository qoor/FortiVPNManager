use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The folder the records of update installations are in, with the prepared update below it.
///
/// # Panics
///
/// Panics if the system does not say where programs are installed.
pub(super) fn update_folder() -> PathBuf {
    let programs =
        env::var_os("ProgramFiles").expect("the system says where programs are installed");
    PathBuf::from(programs)
        .join("FortiVPNManager")
        .join("AutoUpdate")
}

/// Makes `folder` for the records of update installations when nothing is there.
pub(super) fn make_update_folder(folder: &Path) -> io::Result<()> {
    match fs::create_dir(folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

/// Makes `folder` for the prepared update when nothing is there.
pub(super) fn make_prepared_folder(folder: &Path) -> io::Result<()> {
    match fs::create_dir(folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
