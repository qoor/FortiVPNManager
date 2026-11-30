use std::io;
use std::ptr;
use std::slice;

use widestring::{U16CStr, U16CString};
use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredEnumerateW,
    CredFree, CredReadW, CredWriteW,
};

/// The secrets one part of this product keeps in the OS secret store: the generic credentials of
/// the account the program runs as whose names start with one service, in Credential Manager.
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
    /// Returns the error when Credential Manager does not take the secret, as when it is longer
    /// than a credential may be.
    ///
    /// # Panics
    ///
    /// Panics if `secret` is 4 GiB or longer.
    pub fn save(&self, name: &str, secret: &[u8]) -> io::Result<()> {
        let target = self.target(name);
        let user = U16CString::from_str_truncate(&self.service);
        let size = u32::try_from(secret.len()).expect("a secret is shorter than 4 GiB");
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_ptr().cast_mut(),
            CredentialBlobSize: size,
            CredentialBlob: secret.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: user.as_ptr().cast_mut(),
            ..CREDENTIALW::default()
        };
        // SAFETY: the credential, its two wide C strings and its bytes live through the call,
        // which only reads them.
        if unsafe { CredWriteW(&raw const credential, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Every secret that is kept, with its name. A secret that cannot be read has the error in its
    /// place.
    ///
    /// # Errors
    ///
    /// Returns the error when Credential Manager does not list the secrets.
    pub fn load_all(&self) -> io::Result<Vec<(String, io::Result<Vec<u8>>)>> {
        let filter = self.target("*");
        let mut count = 0;
        let mut found: *mut *mut CREDENTIALW = ptr::null_mut();
        // SAFETY: the filter is a wide C string that lives through the call, and the count and
        // the list are written to variables that do.
        if unsafe { CredEnumerateW(filter.as_ptr(), 0, &raw mut count, &raw mut found) } == 0 {
            let error = io::Error::last_os_error();
            return if not_found(&error) {
                Ok(Vec::new())
            } else {
                Err(error)
            };
        }
        // SAFETY: after a success `found` points to `count` credentials, each with a wide C string
        // as its name, until the list is freed, which happens once, after the names are copied.
        let targets: Vec<U16CString> = unsafe {
            let targets = slice::from_raw_parts(found, count as usize)
                .iter()
                .map(|credential| U16CStr::from_ptr_str((**credential).TargetName).to_ucstring())
                .collect();
            CredFree(found.cast());
            targets
        };
        let prefix = format!("{}/", self.service);
        Ok(targets
            .iter()
            .filter_map(|target| {
                let name = target.to_string().ok()?.strip_prefix(&prefix)?.to_owned();
                Some((name, read(target)))
            })
            .collect())
    }

    /// Removes the secret kept under `name`. One that is not there is removed already.
    ///
    /// # Errors
    ///
    /// Returns the error when Credential Manager does not remove the secret.
    pub fn delete(&self, name: &str) -> io::Result<()> {
        let target = self.target(name);
        // SAFETY: the name is a wide C string that lives through the call.
        if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            let error = io::Error::last_os_error();
            if !not_found(&error) {
                return Err(error);
            }
        }
        Ok(())
    }

    fn target(&self, name: &str) -> U16CString {
        U16CString::from_str_truncate(format!("{}/{name}", self.service))
    }
}

fn not_found(error: &io::Error) -> bool {
    error.raw_os_error() == i32::try_from(ERROR_NOT_FOUND).ok()
}

fn read(target: &U16CStr) -> io::Result<Vec<u8>> {
    let mut found: *mut CREDENTIALW = ptr::null_mut();
    // SAFETY: the name is a wide C string that lives through the call, and the credential is
    // written to a variable that does.
    if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &raw mut found) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: after a success `found` points to a credential whose bytes are as many as it says,
    // until it is freed, which happens once, after the bytes are copied.
    let secret = unsafe {
        let credential = &*found;
        let secret = if credential.CredentialBlobSize == 0 {
            Vec::new()
        } else {
            slice::from_raw_parts(
                credential.CredentialBlob,
                credential.CredentialBlobSize as usize,
            )
            .to_vec()
        };
        CredFree(found.cast());
        secret
    };
    Ok(secret)
}

#[cfg(test)]
mod tests;
