use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Opens the log file at `path` for lines to be added, making it when it is not there.
pub(super) fn open_log_file(path: &Path, private: bool) -> io::Result<File> {
    let mode = if private { 0o600 } else { 0o666 };
    OpenOptions::new()
        .append(true)
        .create(true)
        .mode(mode)
        .open(path)
}
