use std::fmt::Write as _;
use std::path::Path;
use std::str;

use fvm_common_base::protocol::{
    UpdateFile, UpdatePrepareRequest, UpdateRefusal, UpdateRefusalReason, Version,
};
use ring::signature::{ED25519, UnparsedPublicKey};

use super::UpdateManager;
use super::installer::Installer;

/// A refused request: the answer to the app, and why in English for the logs.
pub(super) struct Refused {
    pub(super) answer: UpdateRefusal,
    pub(super) why: String,
}

impl Refused {
    pub(super) fn new(reason: UpdateRefusalReason, file: Option<UpdateFile>, why: String) -> Self {
        Self {
            answer: UpdateRefusal { reason, file },
            why,
        }
    }
}

/// The installer's file name and the version it names, when every path of the request is absolute
/// and does not start with two slashes or backslashes, and the installer is named
/// `FortiVPNManager-<version>` with the extension of the OS's installers.
pub(super) fn check_request(request: &UpdatePrepareRequest) -> Result<(String, Version), Refused> {
    let paths = [
        (&request.installer, UpdateFile::Installer),
        (&request.checksums, UpdateFile::Checksums),
        (&request.signature, UpdateFile::Signature),
    ];
    for (path, file) in paths {
        let separator = |at: usize| matches!(path.as_bytes().get(at), Some(b'/' | b'\\'));
        if !Path::new(path).is_absolute() || (separator(0) && separator(1)) {
            return Err(Refused::new(
                UpdateRefusalReason::InvalidValue,
                Some(file),
                format!(
                    "the path of the {} is not an absolute path of this computer",
                    file_text(file)
                ),
            ));
        }
    }
    Path::new(&request.installer)
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| Some((name.to_owned(), installer_version(name)?)))
        .ok_or_else(|| {
            Refused::new(
                UpdateRefusalReason::InvalidValue,
                Some(UpdateFile::Installer),
                format!(
                    "the installer is not named FortiVPNManager-<version>.{}",
                    UpdateManager::INSTALLER_EXTENSION
                ),
            )
        })
}

/// The version an installer's file name names, when it is `FortiVPNManager-<version>` with the
/// extension of the OS's installers.
pub(super) fn installer_version(name: &str) -> Option<Version> {
    let version = name
        .strip_prefix("FortiVPNManager-")?
        .strip_suffix(UpdateManager::INSTALLER_EXTENSION)?
        .strip_suffix('.')?;
    Version::parse(version)
}

/// Whether `signature` is the Ed25519 signature of `checksums` by the key whose public key is
/// `key`.
pub(super) fn signature_matches(key: &[u8], checksums: &[u8], signature: &[u8]) -> bool {
    UnparsedPublicKey::new(&ED25519, key)
        .verify(checksums, signature)
        .is_ok()
}

/// The SHA-256 hash the checksum file lists for the file `name`, in lowercase hexadecimal. The
/// file is a list of lines that each end with a newline and hold a hash of 64 lowercase hexadecimal
/// digits, two spaces and a file name.
///
/// The error says why in English when the file is not such a list, or does not list `name` exactly
/// once.
pub(super) fn listed_hash<'a>(checksums: &'a [u8], name: &str) -> Result<&'a str, String> {
    let malformed = || "the checksum file is not a list of SHA-256 hashes".to_owned();
    let lines = str::from_utf8(checksums)
        .ok()
        .and_then(|text| text.strip_suffix('\n'))
        .ok_or_else(malformed)?;
    let mut listed = None;
    for line in lines.split('\n') {
        let (hash, listed_name) = line
            .split_at_checked(64)
            .and_then(|(hash, rest)| Some((hash, rest.strip_prefix("  ")?)))
            .filter(|(hash, listed_name)| {
                !listed_name.is_empty()
                    && hash
                        .bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
            })
            .ok_or_else(malformed)?;
        if listed_name == name && listed.replace(hash).is_some() {
            return Err(format!("the checksum file lists {name} more than once"));
        }
    }
    listed.ok_or_else(|| format!("the checksum file does not list {name}"))
}

/// `bytes` in lowercase hexadecimal.
pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// The name of `file` in English, for the logs.
pub(super) fn file_text(file: UpdateFile) -> &'static str {
    match file {
        UpdateFile::Installer => "installer",
        UpdateFile::Checksums => "checksum file",
        UpdateFile::Signature => "signature",
    }
}

#[cfg(test)]
mod tests;
