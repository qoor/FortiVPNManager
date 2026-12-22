#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use fvm_user_protocol::ui::OsError;

/// What the auth manager asks of the OS to show a page to the user.
pub(super) trait Browser {
    /// Opens `url` in the user's default browser.
    ///
    /// # Errors
    ///
    /// Returns the OS's error.
    fn open_in_browser(url: &str) -> Result<(), OsError>;
}
