use std::io;
use std::path::PathBuf;

/// The folder the Helper's log files are in.
///
/// # Errors
///
/// Returns none.
pub fn helper_logs() -> io::Result<PathBuf> {
    Ok(PathBuf::from("/Library/Logs/FortiVPNManager"))
}
