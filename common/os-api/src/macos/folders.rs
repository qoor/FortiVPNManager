use std::env;
use std::path::PathBuf;

/// The folder the Helper's log files are in.
#[must_use]
pub fn helper_logs() -> PathBuf {
    PathBuf::from("/Library/Logs/FortiVPNManager")
}

/// The folder the app's log files are in, for the user who runs it.
///
/// # Panics
///
/// Panics if the system does not say where the user's home folder is.
#[must_use]
pub fn app_logs() -> PathBuf {
    env::home_dir()
        .expect("the system says where the user's home folder is")
        .join("Library/Logs/FortiVPNManager")
}
