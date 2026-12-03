use std::env;

use ring::signature::{Ed25519KeyPair, KeyPair};

use super::*;

const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn installer_name(version: &str) -> String {
    format!(
        "FortiVPNManager-{version}.{}",
        UpdateManager::INSTALLER_EXTENSION
    )
}

/// An absolute path of the OS to `name`.
fn absolute(name: &str) -> String {
    env::temp_dir().join(name).to_str().unwrap().to_owned()
}

fn request(installer: String, checksums: String, signature: String) -> UpdatePrepareRequest {
    UpdatePrepareRequest {
        installer,
        checksums,
        signature,
    }
}

fn refusal(result: Result<(String, Version), Refused>) -> UpdateRefusal {
    match result {
        Ok(_) => panic!("the request was taken"),
        Err(refused) => refused.answer,
    }
}

#[test]
fn a_request_of_absolute_paths_to_a_named_installer_is_taken() {
    let taken = check_request(&request(
        absolute(&installer_name("26.10.0")),
        absolute("SHA256SUMS.txt"),
        absolute("SHA256SUMS.txt.sig"),
    ));
    let Ok((name, version)) = taken else {
        panic!("the request was refused");
    };
    assert_eq!(name, installer_name("26.10.0"));
    assert_eq!(version, Version::parse("26.10.0").unwrap());
}

#[test]
fn a_path_that_is_not_absolute_is_refused_with_its_file() {
    let installer = absolute(&installer_name("26.3.0"));
    let checksums = absolute("SHA256SUMS.txt");
    let signature = absolute("SHA256SUMS.txt.sig");
    let relative = installer_name("26.3.0");
    let cases = [
        (
            request(relative.clone(), checksums.clone(), signature.clone()),
            UpdateFile::Installer,
        ),
        (
            request(installer.clone(), "SHA256SUMS.txt".to_owned(), signature),
            UpdateFile::Checksums,
        ),
        (
            request(installer, checksums, String::new()),
            UpdateFile::Signature,
        ),
    ];
    for (request, file) in cases {
        assert_eq!(
            refusal(check_request(&request)),
            UpdateRefusal {
                reason: UpdateRefusalReason::InvalidValue,
                file: Some(file),
            }
        );
    }
}

#[test]
fn a_path_of_another_computer_or_of_a_device_is_refused() {
    let name = installer_name("26.3.0");
    for path in [
        format!(r"\\host\share\{name}"),
        format!("//host/share/{name}"),
        format!(r"\\?\C:\Users\alice\{name}"),
        format!(r"\\.\pipe\{name}"),
        format!(r"/\host\share\{name}"),
    ] {
        let request = request(
            path.clone(),
            absolute("SHA256SUMS.txt"),
            absolute("SHA256SUMS.txt.sig"),
        );
        assert_eq!(
            refusal(check_request(&request)),
            UpdateRefusal {
                reason: UpdateRefusalReason::InvalidValue,
                file: Some(UpdateFile::Installer),
            },
            "{path}"
        );
    }
}

#[test]
fn an_installer_not_named_with_its_version_is_refused() {
    let extension = UpdateManager::INSTALLER_EXTENSION;
    for name in [
        format!("setup.{extension}"),
        format!("FortiVPNManager-26.3.{extension}"),
        "FortiVPNManager-26.3.0.zip".to_owned(),
        format!("FortiVPNManager-26.3.0-beta.{extension}"),
        format!("fortivpnmanager-26.3.0.{extension}"),
    ] {
        let request = request(
            absolute(&name),
            absolute("SHA256SUMS.txt"),
            absolute("SHA256SUMS.txt.sig"),
        );
        assert_eq!(
            refusal(check_request(&request)),
            UpdateRefusal {
                reason: UpdateRefusalReason::InvalidValue,
                file: Some(UpdateFile::Installer),
            },
            "{name}"
        );
    }
}

#[test]
fn an_installer_name_gives_its_version() {
    assert_eq!(
        installer_version(&installer_name("26.3.0")),
        Version::parse("26.3.0")
    );
    assert_eq!(installer_version("FortiVPNManager-26.3.0"), None);
    assert_eq!(
        installer_version(&format!("{}.tmp", installer_name("26.3.0"))),
        None
    );
}

#[test]
fn a_signature_matches_only_what_its_key_signed() {
    let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let other = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
    let checksums = format!("{ABC_SHA256}  {}\n", installer_name("26.3.0"));
    let signature = key.sign(checksums.as_bytes());
    let public = key.public_key().as_ref();
    assert!(signature_matches(
        public,
        checksums.as_bytes(),
        signature.as_ref()
    ));
    assert!(!signature_matches(
        public,
        checksums.replace("26.3.0", "26.4.0").as_bytes(),
        signature.as_ref()
    ));
    assert!(!signature_matches(
        other.public_key().as_ref(),
        checksums.as_bytes(),
        signature.as_ref()
    ));
    assert!(!signature_matches(public, checksums.as_bytes(), b"short"));
}

#[test]
fn the_checksum_file_lists_the_hash_of_each_file_once() {
    let other = "0".repeat(64);
    let list =
        format!("{other}  FortiVPNManager-26.3.0.msi\n{ABC_SHA256}  FortiVPNManager-26.3.0.pkg\n");
    assert_eq!(
        listed_hash(list.as_bytes(), "FortiVPNManager-26.3.0.pkg"),
        Ok(ABC_SHA256)
    );
    assert!(
        listed_hash(list.as_bytes(), "FortiVPNManager-26.4.0.pkg")
            .unwrap_err()
            .contains("does not list")
    );
    let twice = format!("{list}{other}  FortiVPNManager-26.3.0.pkg\n");
    assert!(
        listed_hash(twice.as_bytes(), "FortiVPNManager-26.3.0.pkg")
            .unwrap_err()
            .contains("more than once")
    );
}

#[test]
fn a_checksum_file_that_is_not_a_list_of_hashes_is_refused() {
    let name = "FortiVPNManager-26.3.0.pkg";
    for list in [
        format!("{ABC_SHA256}  {name}"),
        format!("{}  {name}\n", ABC_SHA256.to_uppercase()),
        format!("{ABC_SHA256} {name}\n"),
        format!("{}  {name}\n", &ABC_SHA256[1..]),
        format!("{ABC_SHA256}  \n"),
        format!("{ABC_SHA256}  {name}\n\n"),
        String::new(),
    ] {
        assert!(
            listed_hash(list.as_bytes(), name)
                .unwrap_err()
                .contains("not a list"),
            "{list:?}"
        );
    }
    assert!(listed_hash(&[0xff, b'\n'], name).is_err());
}

#[test]
fn bytes_are_written_in_lowercase_hexadecimal() {
    assert_eq!(hex(&[0x00, 0x0f, 0xab, 0xff]), "000fabff");
    assert_eq!(hex(&[]), "");
}
