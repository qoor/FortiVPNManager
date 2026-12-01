mod check;

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use fvm_common_base::constants::VERSION;
use fvm_common_base::protocol::{
    AppResponse, LogLevel, PreparedUpdateDiscardRequest, PreparedUpdateDiscardResponse,
    PreparedUpdateReadRequest, PreparedUpdateReadResponse, UpdateFile, UpdateInstallRequest,
    UpdateInstallResponse, UpdatePrepareRequest, UpdatePrepareResponse, UpdateRefusalReason,
    Version,
};
use fvm_common_os_api::folders;
use fvm_common_os_api::installer::{self, Installation};
use fvm_system_log::LogManager;
use fvm_system_protocol::service::{Requester, ServiceClient, ServiceMessage};
use ring::digest::{Context, SHA256};

use self::check::{Refused, file_text};

/// The public key of the key that signs the checksum files of the releases.
const PUBLIC_KEY: [u8; 32] = [
    0x3d, 0x5f, 0xad, 0x4b, 0xd3, 0x6c, 0xe5, 0xe1, 0x76, 0xe0, 0x66, 0x67, 0x34, 0x10, 0x91, 0x8a,
    0xd3, 0x39, 0xfc, 0x2d, 0x6b, 0x58, 0x84, 0x4c, 0x3e, 0xb0, 0x49, 0x3d, 0xbb, 0xb3, 0xb6, 0xcb,
];
/// The folder below the records that holds the prepared update.
const PREPARED: &str = "prepared";
/// What the installer's name ends with while it is copied and checked.
const DRAFT_SUFFIX: &str = ".tmp";
const STARTED_SUFFIX: &str = ".started";
const RESULT_SUFFIX: &str = ".result";

/// One piece of work for the update manager.
pub enum UpdateWork {
    /// Make a downloaded installer ready to install.
    Prepare(Requester, UpdatePrepareRequest),
    /// Install the prepared update.
    Install(Requester, UpdateInstallRequest),
    /// Answer with the prepared update.
    ReadPrepared(Requester, PreparedUpdateReadRequest),
    /// Delete the prepared update.
    DiscardPrepared(Requester, PreparedUpdateDiscardRequest),
    Stop,
}

/// The Helper's part of an update: checking the installer, keeping it and running it.
pub struct UpdateManager {
    service: ServiceClient,
    queue: Sender<UpdateWork>,
    work: Mutex<Receiver<UpdateWork>>,
    updates: Updates,
    /// The thread that waits for the installer program, once one was started.
    installation: Mutex<Option<JoinHandle<()>>>,
}

/// The folders of the updates.
struct Updates {
    /// The records of the installations, with the prepared update below it.
    records: PathBuf,
    prepared: PathBuf,
}

/// What the folder of the prepared update holds.
enum Held {
    Nothing,
    /// An update newer than the version running: the installer and its version.
    Newer(PathBuf, Version),
    /// An update that is not newer than the version running, which was deleted.
    Outdated(Version),
}

impl UpdateManager {
    /// Creates the manager with the client it tells the main service through.
    #[must_use]
    pub fn new(service: ServiceClient) -> Self {
        let (queue, work) = mpsc::channel();
        let records = folders::update_records();
        Self {
            service,
            queue,
            work: Mutex::new(work),
            updates: Updates {
                prepared: records.join(PREPARED),
                records,
            },
            installation: Mutex::new(None),
        }
    }

    /// Makes the folders of the records and of the prepared update. Without them the manager still
    /// runs, and refuses to prepare or install an update.
    ///
    /// # Panics
    ///
    /// Panics if a folder cannot be made and the logs were not made ready.
    pub fn init(&self) {
        let made = folders::make_update_records(&self.updates.records)
            .map(|()| &self.updates.prepared)
            .and_then(|prepared| folders::make_records(prepared));
        if let Err(error) = made {
            log(
                LogLevel::Error,
                &format!(
                    "the folders of the updates in {} cannot be made: {error}",
                    self.updates.records.display()
                ),
            );
        }
    }

    /// Puts one piece of work into the manager's queue.
    ///
    /// # Panics
    ///
    /// Panics if the other end of the queue is gone, which the manager holds.
    pub fn push(&self, work: UpdateWork) {
        self.queue
            .send(work)
            .expect("the manager holds the other end of its queue");
    }

    /// Takes the manager's work one at a time until it is told to stop. An installer program that
    /// is running is not waited for.
    ///
    /// # Panics
    ///
    /// Panics if the logs were not made ready, or the thread that waits for an installer program
    /// cannot be started.
    pub fn run(&self) {
        loop {
            match self.next_work() {
                UpdateWork::Prepare(requester, request) => self.prepare(requester, &request),
                UpdateWork::Install(requester, request) => self.install(requester, &request),
                UpdateWork::ReadPrepared(requester, request) => {
                    self.read_prepared(requester, &request);
                }
                UpdateWork::DiscardPrepared(requester, request) => {
                    self.discard_prepared(requester, &request);
                }
                UpdateWork::Stop => break,
            }
        }
    }

    fn next_work(&self) -> UpdateWork {
        self.work
            .lock()
            .expect("no thread panicked with it")
            .recv()
            .expect("the manager holds the other end of its queue")
    }

    /// Copies the files the request names into the folder of the prepared update and checks them
    /// there, so that a file the app changes meanwhile changes nothing. The update prepared before
    /// is deleted first, and what was copied is deleted when a check fails.
    fn prepare(&self, requester: Requester, request: &UpdatePrepareRequest) {
        let prepared = self
            .refuse_while_installing()
            .and_then(|()| self.updates.prepare(request));
        let response = match prepared {
            Ok(version) => {
                log(LogLevel::Info, &format!("the update {version} is prepared"));
                UpdatePrepareResponse {
                    version: Some(version),
                    refusal: None,
                }
            }
            Err(refused) => {
                refuse("prepare", &refused);
                UpdatePrepareResponse {
                    version: None,
                    refusal: Some(refused.answer),
                }
            }
        };
        self.reply(requester, AppResponse::PrepareUpdate(response));
    }

    /// Starts the OS's installer program on the prepared update, after the update can be
    /// installed, and answers with what the app waits for. A thread waits for the program to end,
    /// then deletes the prepared update.
    fn install(&self, requester: Requester, request: &UpdateInstallRequest) {
        let started = self
            .refuse_while_installing()
            .and_then(|()| self.start_installation(request.install));
        let response = match started {
            Ok(installer) => UpdateInstallResponse {
                installer,
                refusal: None,
            },
            Err(refused) => {
                refuse("install", &refused);
                UpdateInstallResponse {
                    installer: None,
                    refusal: Some(refused.answer),
                }
            }
        };
        self.reply(requester, AppResponse::InstallUpdate(response));
    }

    /// Starts the installation numbered `install`, and answers the installer program's process
    /// number when the app waits for it.
    fn start_installation(&self, install: u64) -> Result<Option<u32>, Refused> {
        let (installer, version) = match self.updates.held() {
            Ok(Held::Newer(installer, version)) => (installer, version),
            Ok(Held::Nothing) => {
                return Err(Refused::new(
                    UpdateRefusalReason::NothingPrepared,
                    None,
                    "no update is prepared".to_owned(),
                ));
            }
            Ok(Held::Outdated(version)) => return Err(not_newer(version)),
            Err(error) => return Err(helper_failed("the prepared update cannot be read", &error)),
        };
        let started = self
            .updates
            .record_start(install)
            .map_err(|error| helper_failed("the start cannot be recorded", &error))?;
        let installation =
            installer::start_installation(&installer, &self.updates.records, install).map_err(
                |error| {
                    let _ = fs::remove_file(&started);
                    helper_failed("the installer program cannot be started", &error)
                },
            )?;
        log(
            LogLevel::Info,
            &format!("the installation {install} of the update {version} started"),
        );
        let process = installation.process();
        let prepared = self.updates.prepared.clone();
        let waiter = thread::Builder::new()
            .name("fvm-update-wait".to_owned())
            .spawn(move || wait_for(installation, install, &prepared))
            .expect("the thread that waits for the installer program can be started");
        *self.installation() = Some(waiter);
        Ok(process)
    }

    /// Answers with the version of the prepared update. An update that is not newer than the
    /// version running is deleted, and answered as none.
    fn read_prepared(&self, requester: Requester, _request: &PreparedUpdateReadRequest) {
        let version = match self.updates.held() {
            Ok(Held::Newer(_, version)) => Some(version),
            Ok(Held::Nothing) => None,
            Ok(Held::Outdated(version)) => {
                log(LogLevel::Info, &not_newer(version).why);
                None
            }
            Err(error) => {
                log(
                    LogLevel::Error,
                    &format!("the prepared update cannot be read: {error}"),
                );
                None
            }
        };
        let response = PreparedUpdateReadResponse { version };
        self.reply(requester, AppResponse::ReadPreparedUpdate(response));
    }

    fn discard_prepared(&self, requester: Requester, _request: &PreparedUpdateDiscardRequest) {
        let discarded = self.refuse_while_installing().and_then(|()| {
            clear(&self.updates.prepared)
                .map_err(|error| helper_failed("the prepared update cannot be deleted", &error))
        });
        let refusal = match discarded {
            Ok(()) => {
                log(LogLevel::Info, "the prepared update is deleted");
                None
            }
            Err(refused) => {
                refuse("discard", &refused);
                Some(refused.answer)
            }
        };
        let response = PreparedUpdateDiscardResponse { refusal };
        self.reply(requester, AppResponse::DiscardPreparedUpdate(response));
    }

    /// Refuses while the thread that waits for an installer program runs.
    fn refuse_while_installing(&self) -> Result<(), Refused> {
        if self
            .installation()
            .as_ref()
            .is_some_and(|waiter| !waiter.is_finished())
        {
            return Err(Refused::new(
                UpdateRefusalReason::Installing,
                None,
                "an installer program is running".to_owned(),
            ));
        }
        Ok(())
    }

    fn reply(&self, requester: Requester, response: AppResponse) {
        self.service
            .push(ServiceMessage::Replied(requester, response));
    }

    fn installation(&self) -> MutexGuard<'_, Option<JoinHandle<()>>> {
        self.installation
            .lock()
            .expect("no thread panicked with it")
    }
}

impl Updates {
    /// Prepares the update the request names, and answers its version: checks the paths, deletes
    /// the update prepared before, checks the version and the signature of the checksum file, then
    /// keeps the installer when it has the hash the checksum file lists.
    fn prepare(&self, request: &UpdatePrepareRequest) -> Result<Version, Refused> {
        let (name, version) = check::check_request(request)?;
        clear(&self.prepared).map_err(|error| {
            helper_failed("the update prepared before cannot be deleted", &error)
        })?;
        let running = running_version();
        if version <= running {
            return Err(Refused::new(
                UpdateRefusalReason::VersionNotNewer,
                None,
                format!("{version} is not newer than {running}"),
            ));
        }
        let checksums = read(&request.checksums, UpdateFile::Checksums)?;
        let signature = read(&request.signature, UpdateFile::Signature)?;
        if !check::signature_matches(&PUBLIC_KEY, &checksums, &signature) {
            return Err(Refused::new(
                UpdateRefusalReason::SignatureInvalid,
                None,
                "the signature does not match the checksum file".to_owned(),
            ));
        }
        let listed = check::listed_hash(&checksums, &name)
            .map_err(|why| Refused::new(UpdateRefusalReason::ChecksumMismatch, None, why))?;
        self.keep_installer(&request.installer, &name, listed)
            .map(|()| version)
    }

    /// Copies the installer at `source` into the folder as `name` when it has the hash `listed`.
    /// The folder is emptied when it does not, or cannot be copied.
    fn keep_installer(&self, source: &str, name: &str, listed: &str) -> Result<(), Refused> {
        let draft = self.prepared.join(format!("{name}{DRAFT_SUFFIX}"));
        let kept = copy_installer(source, &draft).and_then(|hash| {
            if hash != listed {
                return Err(Refused::new(
                    UpdateRefusalReason::ChecksumMismatch,
                    None,
                    format!("{name} does not have the hash the checksum file lists"),
                ));
            }
            fs::rename(&draft, self.prepared.join(name))
                .map_err(|error| helper_failed("the installer cannot be renamed", &error))
        });
        if kept.is_err() {
            let _ = clear(&self.prepared);
        }
        kept
    }

    /// What the folder of the prepared update holds. An update that is not newer than the version
    /// running is deleted.
    fn held(&self) -> io::Result<Held> {
        let mut found = None;
        for entry in fs::read_dir(&self.prepared)? {
            let path = entry?.path();
            let version = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(check::installer_version);
            if let Some(version) = version {
                found = Some((path, version));
                break;
            }
        }
        match found {
            None => Ok(Held::Nothing),
            Some((installer, version)) if version > running_version() => {
                Ok(Held::Newer(installer, version))
            }
            Some((_, version)) => {
                clear(&self.prepared)?;
                Ok(Held::Outdated(version))
            }
        }
    }

    /// Deletes the records of earlier installations, then records that the installation numbered
    /// `install` starts. Answers the record.
    fn record_start(&self, install: u64) -> io::Result<PathBuf> {
        for entry in fs::read_dir(&self.records)? {
            let path = entry?.path();
            let earlier = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.ends_with(STARTED_SUFFIX) || name.ends_with(RESULT_SUFFIX)
                });
            if earlier {
                fs::remove_file(&path)?;
            }
        }
        let started = self.records.join(format!("{install}{STARTED_SUFFIX}"));
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&started)?;
        Ok(started)
    }
}

/// Opens the file at `source`, which the app named as `file`, when it is a regular file.
fn open(source: &str, file: UpdateFile) -> Result<File, Refused> {
    let opened =
        installer::open_source(Path::new(source)).map_err(|error| unreadable(file, &error))?;
    if !opened
        .metadata()
        .map_err(|error| unreadable(file, &error))?
        .is_file()
    {
        return Err(Refused::new(
            UpdateRefusalReason::Unreadable,
            Some(file),
            format!("the {} is not a regular file", file_text(file)),
        ));
    }
    Ok(opened)
}

/// The content of the file at `source`, which the app named as `file`.
fn read(source: &str, file: UpdateFile) -> Result<Vec<u8>, Refused> {
    let mut content = Vec::new();
    open(source, file)?
        .read_to_end(&mut content)
        .map_err(|error| unreadable(file, &error))?;
    Ok(content)
}

/// Copies the installer at `source` to `copy`, and answers the SHA-256 hash of what was copied in
/// lowercase hexadecimal.
fn copy_installer(source: &str, copy: &Path) -> Result<String, Refused> {
    let mut from = open(source, UpdateFile::Installer)?;
    let mut to = File::create(copy)
        .map_err(|error| helper_failed(&format!("{} cannot be written", copy.display()), &error))?;
    let mut hash = Context::new(&SHA256);
    let mut buffer = vec![0; 1 << 16];
    loop {
        let count = match from.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(unreadable(UpdateFile::Installer, &error)),
        };
        hash.update(&buffer[..count]);
        to.write_all(&buffer[..count]).map_err(|error| {
            helper_failed(&format!("{} cannot be written", copy.display()), &error)
        })?;
    }
    Ok(check::hex(hash.finish().as_ref()))
}

fn unreadable(file: UpdateFile, error: &io::Error) -> Refused {
    Refused::new(
        UpdateRefusalReason::Unreadable,
        Some(file),
        format!("the {} cannot be read: {error}", file_text(file)),
    )
}

/// The version of the running build.
///
/// # Panics
///
/// Panics if the version of this build is not a version.
fn running_version() -> Version {
    Version::parse(VERSION).expect("the build's version is a version")
}

/// Deletes every file in the folder of the prepared update.
fn clear(prepared: &Path) -> io::Result<()> {
    for entry in fs::read_dir(prepared)? {
        fs::remove_file(entry?.path())?;
    }
    Ok(())
}

/// Waits for the installation numbered `install` to end, then deletes the prepared update.
fn wait_for(installation: Installation, install: u64, prepared: &Path) {
    match installation.wait() {
        Ok(Some(code)) => log(
            LogLevel::Info,
            &format!("the installation {install} ended with the exit code {code}"),
        ),
        Ok(None) => log(
            LogLevel::Info,
            &format!("the installation {install} ended, and its result was written"),
        ),
        Err(error) => log(
            LogLevel::Error,
            &format!("the end of the installation {install} cannot be recorded: {error}"),
        ),
    }
    if let Err(error) = clear(prepared) {
        log(
            LogLevel::Error,
            &format!("the prepared update cannot be deleted: {error}"),
        );
    }
}

fn not_newer(version: Version) -> Refused {
    Refused::new(
        UpdateRefusalReason::VersionNotNewer,
        None,
        format!(
            "the prepared update {version} is not newer than {}, and is deleted",
            running_version()
        ),
    )
}

fn helper_failed(what: &str, error: &io::Error) -> Refused {
    Refused::new(
        UpdateRefusalReason::HelperFailed,
        None,
        format!("{what}: {error}"),
    )
}

fn refuse(request: &str, refused: &Refused) {
    log(
        LogLevel::Error,
        &format!("an update {request} request is refused: {}", refused.why),
    );
}

fn log(level: LogLevel, text: &str) {
    LogManager::record_helper(None, level, text);
}

#[cfg(test)]
mod tests;
