use fvm_user_protocol::ui::{OsError, Secret};
use security_framework::base::Error;
use security_framework::item::{ItemClass, ItemSearchOptions, Limit};
use security_framework::passwords::{self, PasswordOptions};
use security_framework_sys::base::errSecItemNotFound;

use super::SecretStore;
use crate::auth::AuthManager;
use crate::auth::rules::SecretItem;

impl SecretStore for AuthManager {
    fn read_secret(item: &SecretItem) -> Result<Option<Secret>, OsError> {
        match passwords::generic_password(PasswordOptions::new_generic_password(
            item.service,
            &item.account,
        )) {
            Ok(value) => Ok(String::from_utf8(value).ok().map(Secret::new)),
            Err(error) if error.code() == errSecItemNotFound => Ok(None),
            Err(error) => Err(os_error(error)),
        }
    }

    fn has_secret(item: &SecretItem) -> Result<bool, OsError> {
        let search = ItemSearchOptions::new()
            .class(ItemClass::generic_password())
            .service(item.service)
            .account(&item.account)
            .load_attributes(true)
            .limit(Limit::Max(1))
            .search();
        match search {
            Ok(_) => Ok(true),
            Err(error) if error.code() == errSecItemNotFound => Ok(false),
            Err(error) => Err(os_error(error)),
        }
    }

    fn write_secret(item: &SecretItem, value: &Secret) -> Result<(), OsError> {
        passwords::set_generic_password(item.service, &item.account, value.expose().as_bytes())
            .map_err(os_error)
    }

    fn delete_secret(item: &SecretItem) -> Result<(), OsError> {
        match passwords::delete_generic_password(item.service, &item.account) {
            Err(error) if error.code() != errSecItemNotFound => Err(os_error(error)),
            _ => Ok(()),
        }
    }
}

fn os_error(error: Error) -> OsError {
    OsError {
        code: Some(i64::from(error.code())),
        text: error.to_string(),
    }
}
