#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::fs::File;
use std::io;
use std::path::Path;

/// What a log folder asks of the OS to keep its files.
pub trait Storage {
    /// Opens the log file at `path` for lines to be added, making it when it is not there.
    /// `private` asks for a file only its owner can read and write.
    ///
    /// # Errors
    ///
    /// Returns the error when the file cannot be opened or made.
    fn open_log_file(path: &Path, private: bool) -> io::Result<File>;
}
