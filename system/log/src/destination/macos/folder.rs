use std::path::PathBuf;

/// The folder the Helper's log files are in.
pub(super) fn log_folder() -> PathBuf {
    PathBuf::from("/Library/Logs/FortiVPNManager")
}
