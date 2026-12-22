use std::io;

use fvm_common_os_api::credentials::{cred_delete, cred_read, cred_write};
use fvm_user_protocol::ui::{OsError, Secret};
use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;

use super::SecretStore;
use crate::auth::AuthManager;
use crate::auth::rules::SecretItem;

impl SecretStore for AuthManager {
    fn read_secret(item: &SecretItem) -> Result<Option<Secret>, OsError> {
        match cred_read(&target(item)) {
            Ok(value) => Ok(String::from_utf8(value).ok().map(Secret::new)),
            Err(error) if is_missing(&error) => Ok(None),
            Err(error) => Err(os_error(&error)),
        }
    }

    fn has_secret(item: &SecretItem) -> Result<bool, OsError> {
        match cred_read(&target(item)) {
            Ok(_) => Ok(true),
            Err(error) if is_missing(&error) => Ok(false),
            Err(error) => Err(os_error(&error)),
        }
    }

    fn write_secret(item: &SecretItem, value: &Secret) -> Result<(), OsError> {
        cred_write(&target(item), &item.account, value.expose().as_bytes())
            .map_err(|error| os_error(&error))
    }

    fn delete_secret(item: &SecretItem) -> Result<(), OsError> {
        match cred_delete(&target(item)) {
            Err(error) if !is_missing(&error) => Err(os_error(&error)),
            _ => Ok(()),
        }
    }
}

/// The name of the credential: the item's service and account.
fn target(item: &SecretItem) -> String {
    format!("{}/{}", item.service, item.account)
}

fn is_missing(error: &io::Error) -> bool {
    error.raw_os_error() == i32::try_from(ERROR_NOT_FOUND).ok()
}

fn os_error(error: &io::Error) -> OsError {
    OsError {
        code: error.raw_os_error().map(i64::from),
        text: error.to_string(),
    }
}
