use std::io;

use security_framework::base::Error;
use security_framework::item::{ItemClass, ItemSearchOptions, Limit, SearchResult};
use security_framework::os::macos::keychain::SecKeychain;

const SYSTEM_KEYCHAIN: &str = "/Library/Keychains/System.keychain";
/// The status the keychain gives when no item matches.
const ITEM_NOT_FOUND: i32 = -25_300;

/// The secrets one part of this product keeps in the OS secret store: the generic passwords of one
/// service in the System keychain, which root alone writes to.
pub struct SecretStore {
    service: String,
}

impl SecretStore {
    /// The secrets kept under `service`.
    #[must_use]
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }

    /// Keeps `secret` under `name`, in place of a secret of that name.
    ///
    /// # Errors
    ///
    /// Returns the error when the keychain does not take the secret.
    pub fn save(&self, name: &str, secret: &[u8]) -> io::Result<()> {
        system_keychain()?
            .set_generic_password(&self.service, name, secret)
            .map_err(io::Error::other)
    }

    /// Every secret that is kept, with its name. A secret that cannot be read has the error in its
    /// place.
    ///
    /// # Errors
    ///
    /// Returns the error when the keychain does not list the secrets.
    pub fn load_all(&self) -> io::Result<Vec<(String, io::Result<Vec<u8>>)>> {
        let keychain = system_keychain()?;
        let found = match self
            .items(&keychain)
            .load_attributes(true)
            .limit(Limit::All)
            .search()
        {
            Ok(found) => found,
            Err(error) if error.code() == ITEM_NOT_FOUND => return Ok(Vec::new()),
            Err(error) => return Err(io::Error::other(error)),
        };
        Ok(found
            .iter()
            .filter_map(|item| item.simplify_dict()?.remove("acct"))
            .map(|name| {
                let secret = self.read(&keychain, &name);
                (name, secret)
            })
            .collect())
    }

    /// Removes the secret kept under `name`. One that is not there is removed already.
    ///
    /// # Errors
    ///
    /// Returns the error when the keychain does not remove the secret.
    pub fn delete(&self, name: &str) -> io::Result<()> {
        match self.items(&system_keychain()?).account(name).delete() {
            Err(error) if error.code() != ITEM_NOT_FOUND => Err(io::Error::other(error)),
            _ => Ok(()),
        }
    }

    fn items(&self, keychain: &SecKeychain) -> ItemSearchOptions {
        let mut options = ItemSearchOptions::new();
        options
            .class(ItemClass::generic_password())
            .service(&self.service)
            .keychains(std::slice::from_ref(keychain));
        options
    }

    fn read(&self, keychain: &SecKeychain, name: &str) -> io::Result<Vec<u8>> {
        let found = self
            .items(keychain)
            .account(name)
            .load_data(true)
            .search()
            .map_err(io::Error::other)?;
        match found.into_iter().next() {
            Some(SearchResult::Data(secret)) => Ok(secret),
            _ => Err(io::Error::from(io::ErrorKind::InvalidData)),
        }
    }
}

fn system_keychain() -> io::Result<SecKeychain> {
    SecKeychain::open(SYSTEM_KEYCHAIN).map_err(|error: Error| io::Error::other(error))
}

#[cfg(test)]
mod tests;
