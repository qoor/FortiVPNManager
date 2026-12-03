#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::io;
use std::path::{Path, PathBuf};

/// What the operation state manager asks of the OS to keep the records a Helper leaves for a later
/// one.
pub trait RecordStorage {
    /// The folder the records a Helper leaves for a later one are in.
    ///
    /// # Panics
    ///
    /// Panics if the system does not say where the data of programs is kept.
    fn record_folder() -> PathBuf;

    /// Makes `folder` for the records when nothing is there.
    ///
    /// # Errors
    ///
    /// Returns the error when the folder cannot be made.
    fn make_record_folder(folder: &Path) -> io::Result<()>;
}
