#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;

use crate::SystemLogLevel;

/// What the app's logs ask of the OS to know where the lines go.
pub trait Destination {
    /// The app's part of the OS log, while it is open.
    type SystemLog: Send;

    /// The folder the app's log files are in, for the user who runs it.
    ///
    /// # Panics
    ///
    /// Panics if the system does not say where the user's data is kept.
    fn log_folder() -> PathBuf;

    /// Opens the app's part of the OS log.
    fn open_system_log() -> Self::SystemLog;

    /// Writes one line to the OS log, up to its first NUL. A line the OS does not take is dropped.
    fn write_system_log(log: &Self::SystemLog, level: SystemLogLevel, text: &str);
}
