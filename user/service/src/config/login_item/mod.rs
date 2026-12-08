#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use fvm_user_protocol::ui::{OpenAtLogin, OsError};

/// What the config manager asks of the OS to have the app opened at login.
pub(super) trait LoginItem {
    /// Whether this copy of the app is the installed one, which alone may be opened at login.
    ///
    /// # Panics
    ///
    /// Panics if the system does not say where programs are installed.
    fn is_installed_copy() -> bool;

    /// Asks the OS to open the app at login. Whether it does is known by the state read after.
    ///
    /// # Errors
    ///
    /// Returns the OS's error.
    fn turn_on_open_at_login() -> Result<(), OsError>;

    /// Asks the OS to stop opening the app at login. Whether it stopped is known by the state
    /// read after.
    ///
    /// # Errors
    ///
    /// Returns the OS's error.
    fn turn_off_open_at_login() -> Result<(), OsError>;

    /// Whether the OS opens the app at login: off or on, never unavailable.
    fn open_at_login_state() -> OpenAtLogin;
}
