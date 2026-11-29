use std::env;
use std::io;
use std::path::PathBuf;

/// The folder the Helper's log files are in.
///
/// # Errors
///
/// Returns the error when the system does not say where the data of programs is kept.
pub fn helper_logs() -> io::Result<PathBuf> {
    let data = env::var_os("ProgramData")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "ProgramData is not set"))?;
    Ok(PathBuf::from(data).join("FortiVPNManager").join("Logs"))
}

#[cfg(test)]
mod tests;
