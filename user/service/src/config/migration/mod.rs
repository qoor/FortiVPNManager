#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use fvm_user_protocol::ui::{OsError, Secret};

/// What the settings of a VPN client already set up on the device hold for the app.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct ExistingClientSettings {
    /// Where they were read from: the path of the client's file, or the name of its connection.
    pub source: String,
    pub host: Option<String>,
    /// The client's own default when the settings hold none.
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<Secret>,
    /// Gateway certificates as `pin-sha256:` and the base64 of a SHA-256 hash, each once, in the
    /// order of the settings.
    pub certificate_pins: Vec<String>,
    /// The keys of the settings the app does not take, each once, in the order of the settings.
    pub ignored_keys: Vec<String>,
}

/// What the config manager asks of the OS to load the settings of a VPN client already set up on
/// the device.
pub(super) trait Migration {
    /// Finds the settings of the VPN client already set up on the device, and reads them. They are
    /// only read, never changed. None when no client's settings are found.
    ///
    /// # Errors
    ///
    /// Returns the OS's error when the settings were found but cannot be read.
    ///
    /// # Panics
    ///
    /// Panics if the system does not say where the user's home folder is.
    fn existing_settings() -> Result<Option<ExistingClientSettings>, OsError>;
}
