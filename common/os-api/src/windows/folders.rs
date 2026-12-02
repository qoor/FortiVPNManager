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

/// The folder the app's log files are in, for the user who runs it.
///
/// # Panics
///
/// Panics if the system does not say where the user's own data is kept.
#[must_use]
pub fn app_logs() -> PathBuf {
    let data = env::var_os("LOCALAPPDATA").expect("the system says where the user's data is kept");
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

/// The folder the records of update installations are in, with the prepared update below it.
///
/// # Panics
///
/// Panics if the system does not say where programs are installed.
#[must_use]
pub fn update_records() -> PathBuf {
    let programs =
        env::var_os("ProgramFiles").expect("the system says where programs are installed");
    PathBuf::from(programs)
        .join("FortiVPNManager")
        .join("AutoUpdate")
}

/// Makes `folder` for the records of update installations when nothing is there.
///
/// # Errors
///
/// Returns the error when the folder cannot be made.
pub fn make_update_records(folder: &Path) -> io::Result<()> {
    make_records(folder)
}

/// Makes `folder` for files of the Helper's own when nothing is there, such as its records or the
/// prepared update.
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
