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

#[cfg(test)]
mod tests;
