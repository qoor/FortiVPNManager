use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// Opens the log file at `path` for lines to be added, making it when it is not there. A file made
/// here takes the permissions its folder gives, `private` or not.
pub(super) fn open_log_file(path: &Path, _private: bool) -> io::Result<File> {
    OpenOptions::new().append(true).create(true).open(path)
}
