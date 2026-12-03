#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// What the update manager asks of the OS to keep an update and to run the OS's installer program
/// on it.
pub trait Installer {
    /// The OS's installer program at work on an update.
    type Installation: Send;

    /// The extension of the OS's installers.
    const INSTALLER_EXTENSION: &'static str;

    /// The folder the records of update installations are in, with the prepared update below it.
    ///
    /// # Panics
    ///
    /// Panics if the system does not say where programs are installed.
    fn update_folder() -> PathBuf;

    /// Makes `folder` for the records of update installations when nothing is there.
    ///
    /// # Errors
    ///
    /// Returns the error when the folder cannot be made.
    fn make_update_folder(folder: &Path) -> io::Result<()>;

    /// Makes `folder` for the prepared update when nothing is there.
    ///
    /// # Errors
    ///
    /// Returns the error when the folder cannot be made.
    fn make_prepared_folder(folder: &Path) -> io::Result<()>;

    /// Opens a file an app named, for reading.
    ///
    /// # Errors
    ///
    /// Returns the error when the file cannot be opened.
    fn open_source(path: &Path) -> io::Result<File>;

    /// Starts the OS's installer program on `installer`. The result of the installation numbered
    /// `install` is written to `<install>.result` in `records` once the installation ends.
    ///
    /// # Errors
    ///
    /// Returns the error when the program cannot be started.
    fn start_installer(
        installer: &Path,
        records: &Path,
        install: u64,
    ) -> io::Result<Self::Installation>;

    /// The process number an app waits for to see the installation end; none when the app sees it
    /// by the result.
    fn installer_process(installation: &Self::Installation) -> Option<u32>;

    /// Waits until the installation ended and its result was written. Answers the installer
    /// program's exit code when the Helper sees it.
    ///
    /// # Errors
    ///
    /// Returns the error when the end cannot be waited for, or the result was not written.
    ///
    /// # Panics
    ///
    /// Panics if the installer program ended without an exit code, which a process on Windows
    /// does not.
    fn wait_for_installation(installation: Self::Installation) -> io::Result<Option<i32>>;
}
