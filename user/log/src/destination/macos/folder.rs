use std::env;
use std::path::PathBuf;

/// The folder the app's log files are in, for the user who runs it.
///
/// # Panics
///
/// Panics if the system does not say where the user's home folder is.
pub(super) fn log_folder() -> PathBuf {
    env::home_dir()
        .expect("the system says where the user's home folder is")
        .join("Library/Logs/FortiVPNManager")
}
