use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The folder the records a Helper leaves for a later one are in.
///
/// # Panics
///
/// Panics if the system does not say where the data of programs is kept.
pub(super) fn record_folder() -> PathBuf {
    let data = env::var_os("ProgramData").expect("the system says where program data is kept");
    PathBuf::from(data).join("FortiVPNManager")
}

/// Makes `folder` for the records when nothing is there.
pub(super) fn make_record_folder(folder: &Path) -> io::Result<()> {
    match fs::create_dir(folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
