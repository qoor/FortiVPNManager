#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use fvm_user_protocol::ui::{OsError, Secret};

use super::rules::SecretItem;

/// What the auth manager asks of the secret store of the OS, for the account the app runs as.
pub(super) trait SecretStore {
    /// The value kept as `item`; None when there is none.
    ///
    /// # Errors
    ///
    /// Returns the OS's error.
    fn read_secret(item: &SecretItem) -> Result<Option<Secret>, OsError>;

    /// Whether a value is kept as `item`, without reading it.
    ///
    /// # Errors
    ///
    /// Returns the OS's error.
    fn has_secret(item: &SecretItem) -> Result<bool, OsError>;

    /// Keeps `value` as `item`, in place of a value kept before.
    ///
    /// # Errors
    ///
    /// Returns the OS's error.
    fn write_secret(item: &SecretItem, value: &Secret) -> Result<(), OsError>;

    /// Removes the value kept as `item`; there being none counts as removed.
    ///
    /// # Errors
    ///
    /// Returns the OS's error.
    fn delete_secret(item: &SecretItem) -> Result<(), OsError>;
}
