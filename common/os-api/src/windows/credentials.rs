use std::io;
use std::ptr;
use std::slice;

use widestring::U16CString;
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};

/// Keeps `blob` in Credential Manager as the generic credential `target_name` of the account the
/// program runs as, with `user_name` as its user name, for every sign-in of that account on this
/// computer, in place of a credential of that name.
///
/// # Errors
///
/// Returns the error Windows gives when Credential Manager does not take the credential, as when
/// `blob` is longer than a credential may be.
///
/// # Panics
///
/// Panics if `blob` is 4 GiB or longer.
pub fn cred_write(target_name: &str, user_name: &str, blob: &[u8]) -> io::Result<()> {
    let target = U16CString::from_str_truncate(target_name);
    let user = U16CString::from_str_truncate(user_name);
    let size = u32::try_from(blob.len()).expect("a credential blob is shorter than 4 GiB");
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_ptr().cast_mut(),
        CredentialBlobSize: size,
        CredentialBlob: blob.as_ptr().cast_mut(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: user.as_ptr().cast_mut(),
        ..CREDENTIALW::default()
    };
    // SAFETY: the credential, its two wide C strings and its bytes live through the call, which
    // only reads them.
    if unsafe { CredWriteW(&raw const credential, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The bytes of the generic credential `target_name` of the account the program runs as, in
/// Credential Manager.
///
/// # Errors
///
/// Returns the error Windows gives when Credential Manager does not give the credential, as when
/// there is none of that name.
pub fn cred_read(target_name: &str) -> io::Result<Vec<u8>> {
    let target = U16CString::from_str_truncate(target_name);
    let mut found: *mut CREDENTIALW = ptr::null_mut();
    // SAFETY: the name is a wide C string that lives through the call, and the credential is
    // written to a variable that does.
    if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &raw mut found) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: after a success `found` points to a credential whose bytes are as many as it says,
    // until it is freed, which happens once, after the bytes are copied.
    let blob = unsafe {
        let credential = &*found;
        let blob = if credential.CredentialBlobSize == 0 {
            Vec::new()
        } else {
            slice::from_raw_parts(
                credential.CredentialBlob,
                credential.CredentialBlobSize as usize,
            )
            .to_vec()
        };
        CredFree(found.cast());
        blob
    };
    Ok(blob)
}

/// Removes the generic credential `target_name` of the account the program runs as from
/// Credential Manager.
///
/// # Errors
///
/// Returns the error Windows gives when Credential Manager does not remove the credential, as
/// when there is none of that name.
pub fn cred_delete(target_name: &str) -> io::Result<()> {
    let target = U16CString::from_str_truncate(target_name);
    // SAFETY: the name is a wide C string that lives through the call.
    if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
