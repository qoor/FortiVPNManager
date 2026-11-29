use std::env;
use std::path::PathBuf;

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

#[cfg(test)]
mod tests;
