use std::ops::Deref;
use std::process;

use fvm_common_base::protocol::UpdateRefusal;
use fvm_common_os_api::installer::INSTALLER_EXTENSION;
use ring::digest::digest;
use ring::signature::Ed25519KeyPair;

use super::*;

/// An empty folder for one test, deleted when the test ends.
struct TestFolder(PathBuf);

impl TestFolder {
    fn new(test: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "fvm-system-service-test-update-{}-{test}",
            process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }
}

impl Deref for TestFolder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let deleted = fs::remove_dir_all(&self.0);
        if !std::thread::panicking() {
            deleted.unwrap();
        }
    }
}

/// The folders of the updates in `root`, made.
fn updates(root: &Path) -> Updates {
    let records = root.join("records");
    let prepared = records.join(PREPARED);
    fs::create_dir_all(&prepared).unwrap();
    Updates { records, prepared }
}

/// A version newer than the running build's.
fn newer() -> String {
    format!("{}.0.0", running_version().major + 1)
}

fn installer_name(version: &str) -> String {
    format!("FortiVPNManager-{version}.{INSTALLER_EXTENSION}")
}

/// A release of `version` in the folder `downloads` of `root`: the installer, the checksum file
/// that lists the installer's hash, and that file's signature by a key the Helper does not trust.
fn release(root: &Path, version: &str) -> UpdatePrepareRequest {
    let downloads = root.join("downloads");
    fs::create_dir_all(&downloads).unwrap();
    let installer = downloads.join(installer_name(version));
    fs::write(&installer, b"installer").unwrap();
    let checksums = downloads.join("SHA256SUMS.txt");
    let list = format!("{}  {}\n", sha256(b"installer"), installer_name(version));
    fs::write(&checksums, &list).unwrap();
    let signature = downloads.join("SHA256SUMS.txt.sig");
    let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    fs::write(&signature, key.sign(list.as_bytes())).unwrap();
    UpdatePrepareRequest {
        installer: text(&installer),
        checksums: text(&checksums),
        signature: text(&signature),
    }
}

fn sha256(content: &[u8]) -> String {
    check::hex(digest(&SHA256, content).as_ref())
}

fn text(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn refusal<T>(result: Result<T, Refused>) -> UpdateRefusal {
    match result {
        Ok(_) => panic!("the request was taken"),
        Err(refused) => refused.answer,
    }
}

fn refused(reason: UpdateRefusalReason, file: Option<UpdateFile>) -> UpdateRefusal {
    UpdateRefusal { reason, file }
}

/// Puts an earlier prepared update into the folder.
fn prepare_earlier(updates: &Updates) {
    fs::write(updates.prepared.join(installer_name(&newer())), b"before").unwrap();
}

#[test]
fn a_request_with_an_invalid_path_changes_nothing() {
    let root = TestFolder::new("invalid");
    let updates = updates(&root);
    prepare_earlier(&updates);
    let request = UpdatePrepareRequest {
        installer: text(&root.join(format!("setup.{INSTALLER_EXTENSION}"))),
        ..release(&root, &newer())
    };

    assert_eq!(
        refusal(updates.prepare(&request)),
        refused(
            UpdateRefusalReason::InvalidValue,
            Some(UpdateFile::Installer)
        )
    );
    assert_eq!(names(&updates.prepared), [installer_name(&newer())]);
}

#[test]
fn a_version_not_newer_is_refused_before_any_file_is_read() {
    let root = TestFolder::new("not-newer");
    let updates = updates(&root);
    let missing = text(&root.join("missing"));
    for version in [running_version().to_string(), "1.0.0".to_owned()] {
        prepare_earlier(&updates);
        let request = UpdatePrepareRequest {
            checksums: missing.clone(),
            signature: missing.clone(),
            ..release(&root, &version)
        };
        assert_eq!(
            refusal(updates.prepare(&request)),
            refused(UpdateRefusalReason::VersionNotNewer, None),
            "{version}"
        );
        assert_eq!(names(&updates.prepared), Vec::<String>::new());
    }
}

#[test]
fn a_signature_of_another_key_is_refused_before_the_installer_is_read() {
    let root = TestFolder::new("signature");
    let updates = updates(&root);
    prepare_earlier(&updates);
    let request = release(&root, &newer());
    fs::remove_file(&request.installer).unwrap();

    assert_eq!(
        refusal(updates.prepare(&request)),
        refused(UpdateRefusalReason::SignatureInvalid, None)
    );
    assert_eq!(names(&updates.prepared), Vec::<String>::new());
}

#[test]
fn a_checksum_or_signature_file_that_cannot_be_read_is_refused_with_its_file() {
    let root = TestFolder::new("unreadable");
    let updates = updates(&root);
    let missing = text(&root.join("missing"));
    let folder = text(&root);
    let cases = [
        (
            UpdatePrepareRequest {
                checksums: missing.clone(),
                ..release(&root, &newer())
            },
            UpdateFile::Checksums,
        ),
        (
            UpdatePrepareRequest {
                signature: missing,
                ..release(&root, &newer())
            },
            UpdateFile::Signature,
        ),
        (
            UpdatePrepareRequest {
                checksums: folder,
                ..release(&root, &newer())
            },
            UpdateFile::Checksums,
        ),
    ];
    for (request, file) in cases {
        prepare_earlier(&updates);
        assert_eq!(
            refusal(updates.prepare(&request)),
            refused(UpdateRefusalReason::Unreadable, Some(file))
        );
        assert_eq!(names(&updates.prepared), Vec::<String>::new());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_device_named_as_the_checksum_file_is_refused() {
    let root = TestFolder::new("device");
    let updates = updates(&root);
    let request = UpdatePrepareRequest {
        checksums: "/dev/null".to_owned(),
        ..release(&root, &newer())
    };

    assert_eq!(
        refusal(updates.prepare(&request)),
        refused(UpdateRefusalReason::Unreadable, Some(UpdateFile::Checksums))
    );
}

#[test]
fn an_installer_with_the_listed_hash_is_kept_alone_in_the_folder() {
    let root = TestFolder::new("kept");
    let updates = updates(&root);
    let request = release(&root, &newer());
    let name = installer_name(&newer());

    updates
        .keep_installer(&request.installer, &name, &sha256(b"installer"))
        .ok()
        .unwrap();

    assert_eq!(names(&updates.prepared), [name.as_str()]);
    assert_eq!(
        fs::read(updates.prepared.join(&name)).unwrap(),
        b"installer"
    );
}

#[test]
fn an_installer_with_another_hash_is_not_kept() {
    let root = TestFolder::new("other-hash");
    let updates = updates(&root);
    let request = release(&root, &newer());

    assert_eq!(
        refusal(updates.keep_installer(
            &request.installer,
            &installer_name(&newer()),
            &sha256(b"other")
        )),
        refused(UpdateRefusalReason::ChecksumMismatch, None)
    );
    assert_eq!(names(&updates.prepared), Vec::<String>::new());
}

#[test]
fn an_installer_that_cannot_be_read_is_not_kept() {
    let root = TestFolder::new("unreadable-installer");
    let updates = updates(&root);
    let mut sources = vec![text(&root.join("missing")), text(&root)];
    if cfg!(target_os = "macos") {
        sources.push("/dev/null".to_owned());
    }
    for source in sources {
        assert_eq!(
            refusal(updates.keep_installer(&source, &installer_name(&newer()), &sha256(b""))),
            refused(UpdateRefusalReason::Unreadable, Some(UpdateFile::Installer)),
            "{source}"
        );
        assert_eq!(names(&updates.prepared), Vec::<String>::new());
    }
}

#[test]
fn without_the_folder_of_the_prepared_update_the_helper_fails() {
    let root = TestFolder::new("no-folder");
    let updates = updates(&root);
    fs::remove_dir(&updates.prepared).unwrap();

    assert_eq!(
        refusal(updates.prepare(&release(&root, &newer()))),
        refused(UpdateRefusalReason::HelperFailed, None)
    );
    assert!(updates.held().is_err());
}

#[test]
fn only_a_newer_installer_is_held_and_an_older_one_is_deleted() {
    let root = TestFolder::new("held");
    let updates = updates(&root);
    assert!(matches!(updates.held().unwrap(), Held::Nothing));

    let draft = format!("{}{DRAFT_SUFFIX}", installer_name(&newer()));
    fs::write(updates.prepared.join(draft), b"").unwrap();
    assert!(matches!(updates.held().unwrap(), Held::Nothing));

    fs::write(updates.prepared.join(installer_name(&newer())), b"").unwrap();
    let Held::Newer(installer, version) = updates.held().unwrap() else {
        panic!("the newer installer is not held");
    };
    assert_eq!(installer, updates.prepared.join(installer_name(&newer())));
    assert_eq!(Some(version), Version::parse(&newer()));

    clear(&updates.prepared).unwrap();
    let running = running_version().to_string();
    fs::write(updates.prepared.join(installer_name(&running)), b"").unwrap();
    let Held::Outdated(version) = updates.held().unwrap() else {
        panic!("the installer of the running version is held");
    };
    assert_eq!(version, running_version());
    assert_eq!(names(&updates.prepared), Vec::<String>::new());
}

#[test]
fn the_start_of_an_installation_is_recorded_in_place_of_the_records_before() {
    let root = TestFolder::new("records");
    let updates = updates(&root);
    for name in ["5.started", "5.result", "update.log"] {
        fs::write(updates.records.join(name), b"").unwrap();
    }

    let started = updates.record_start(6).unwrap();

    assert_eq!(started, updates.records.join("6.started"));
    assert_eq!(
        names(&updates.records),
        ["6.started", PREPARED, "update.log"]
    );
    assert!(updates.record_start(6).is_ok());
}
