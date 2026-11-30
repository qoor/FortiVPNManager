use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The folder the Helper's log files are in.
///
/// # Panics
///
/// Panics if the system does not say where the data of programs is kept.
#[must_use]
pub fn helper_logs() -> PathBuf {
    let data = env::var_os("ProgramData").expect("the system says where program data is kept");
    PathBuf::from(data).join("FortiVPNManager").join("Logs")
}

/// The folder the records a Helper leaves for a later one are in.
///
/// # Panics
///
/// Panics if the system does not say where the data of programs is kept.
#[must_use]
pub fn helper_records() -> PathBuf {
    let data = env::var_os("ProgramData").expect("the system says where program data is kept");
    PathBuf::from(data).join("FortiVPNManager")
}

/// Makes `folder` for the Helper's records when nothing is there.
///
/// # Errors
///
/// Returns the error when the folder cannot be made.
pub fn make_records(folder: &Path) -> io::Result<()> {
    match fs::create_dir(folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
