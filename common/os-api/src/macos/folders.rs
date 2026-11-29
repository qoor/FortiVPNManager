use std::path::PathBuf;

/// The folder the Helper's log files are in.
#[must_use]
pub fn helper_logs() -> PathBuf {
    PathBuf::from("/Library/Logs/FortiVPNManager")
}
