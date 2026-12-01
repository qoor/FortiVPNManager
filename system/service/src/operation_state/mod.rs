use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};

use fvm_common_base::protocol::{LogLevel, SessionId};
use fvm_common_os_api::folders;
use fvm_common_os_api::secrets::SecretStore;
use fvm_system_log::LogManager;
use fvm_system_protocol::service::{
    ExceptionRoutesRecord, ServiceClient, ServiceMessage, SessionRecord, TunnelSettingsRecord,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The name the records of sessions are kept under in the OS secret store.
const SESSION_STORE: &str = "com.qoor.FortiVPNManager.Helper";
const STATE_FILE: &str = "helper_state.json";
/// Written in full, then renamed over the state file.
const STATE_DRAFT: &str = "helper_state.json.tmp";

/// One piece of work for the operation state manager.
pub enum OperationStateWork {
    /// Report what an earlier Helper left behind.
    CheckLeftovers,
    /// Write the record of something a feature created.
    Save(OperationRecord),
    /// Remove the record of something that was cleaned up.
    Forget(OperationRecord),
    Stop,
}

/// What the Helper writes down so that a later Helper can clean up after it.
pub enum OperationRecord {
    Session(SessionRecord),
    TunnelSettings(TunnelSettingsRecord),
    ExceptionRoutes(ExceptionRoutesRecord),
}

/// The records a Helper leaves for a later one, and what an earlier one left for this one. The
/// records of sessions are kept in the OS secret store, one for each session, and the others in
/// the state file.
pub struct OperationStateManager {
    service: ServiceClient,
    queue: Sender<OperationStateWork>,
    work: Mutex<Receiver<OperationStateWork>>,
    folder: PathBuf,
    sessions: SecretStore,
}

impl OperationStateManager {
    /// Creates the manager with the client it tells the main service through.
    #[must_use]
    pub fn new(service: ServiceClient) -> Self {
        let (queue, work) = mpsc::channel();
        Self {
            service,
            queue,
            work: Mutex::new(work),
            folder: folders::helper_records(),
            sessions: SecretStore::new(SESSION_STORE),
        }
    }

    /// Makes what the manager needs before it can run: the folder the state file is in. Without
    /// the folder the manager still runs, and the records that go to the state file are not kept.
    ///
    /// # Panics
    ///
    /// Panics if the folder cannot be made and the logs were not made ready.
    pub fn init(&self) {
        if let Err(error) = folders::make_records(&self.folder) {
            LogManager::record_helper(
                None,
                LogLevel::Error,
                &format!(
                    "the folder of the records {} cannot be made: {error}",
                    self.folder.display()
                ),
            );
        }
    }

    /// Puts one piece of work into the manager's queue.
    ///
    /// # Panics
    ///
    /// Panics if the other end of the queue is gone, which the manager holds.
    pub fn push(&self, work: OperationStateWork) {
        self.queue
            .send(work)
            .expect("the manager holds the other end of its queue");
    }

    /// Takes the manager's work one at a time until it is told to stop.
    ///
    /// # Panics
    ///
    /// Panics if a record cannot be read, kept or removed and the logs were not made ready.
    pub fn run(&self) {
        loop {
            match self.next_work() {
                OperationStateWork::CheckLeftovers => self.check_leftovers(),
                OperationStateWork::Save(record) => self.save(record),
                OperationStateWork::Forget(record) => self.forget(&record),
                OperationStateWork::Stop => break,
            }
        }
    }

    fn next_work(&self) -> OperationStateWork {
        self.work
            .lock()
            .expect("no thread panicked with it")
            .recv()
            .expect("the manager holds the other end of its queue")
    }

    fn check_leftovers(&self) {
        self.report_sessions();
        self.report_state();
        self.service.push(ServiceMessage::LeftoverCheckFinished);
    }

    fn report_sessions(&self) {
        let kept = match self.sessions.load_all() {
            Ok(kept) => kept,
            Err(error) => {
                LogManager::record_helper(
                    None,
                    LogLevel::Error,
                    &format!("the records of sessions cannot be listed: {error}"),
                );
                return;
            }
        };
        for (name, secret) in kept {
            let unreadable = match secret.map(|secret| serde_json::from_slice(&secret)) {
                Ok(Ok(record)) => {
                    self.service
                        .push(ServiceMessage::LeftoverSessionFound(record));
                    continue;
                }
                Ok(Err(_)) => {
                    format!("the record of session {name} does not have the expected form")
                }
                Err(error) => format!("the record of session {name} cannot be read: {error}"),
            };
            LogManager::record_helper(None, LogLevel::Error, &unreadable);
            if let Err(error) = self.sessions.delete(&name) {
                LogManager::record_helper(
                    None,
                    LogLevel::Error,
                    &format!("the record of session {name} cannot be removed: {error}"),
                );
            }
        }
    }

    fn report_state(&self) {
        let (state, unreadable) = read_state(&self.folder);
        for line in &unreadable {
            LogManager::record_helper(None, LogLevel::Error, line);
        }
        for record in state.tunnel_settings {
            self.service
                .push(ServiceMessage::LeftoverTunnelSettingsFound(record));
        }
        if let Some(record) = state.exception_routes {
            self.service
                .push(ServiceMessage::LeftoverExceptionRoutesFound(record));
        }
    }

    fn save(&self, record: OperationRecord) {
        match record {
            OperationRecord::Session(record) => {
                let session = record.session;
                let saved = serde_json::to_vec(&record)
                    .map_err(io::Error::from)
                    .and_then(|secret| self.sessions.save(&session.to_string(), &secret));
                if let Err(error) = saved {
                    LogManager::record_helper(
                        Some(session),
                        LogLevel::Error,
                        &format!("the record of the session cannot be kept: {error}"),
                    );
                }
            }
            OperationRecord::TunnelSettings(record) => {
                let session = record.session;
                let saved = self.change_state(|state| {
                    state.forget_tunnel_settings(session);
                    state.tunnel_settings.push(record);
                });
                if let Err(error) = saved {
                    LogManager::record_helper(
                        Some(session),
                        LogLevel::Error,
                        &format!("the record of the tunnel settings cannot be kept: {error}"),
                    );
                }
            }
            OperationRecord::ExceptionRoutes(record) => {
                let saved = self.change_state(|state| state.exception_routes = Some(record));
                if let Err(error) = saved {
                    LogManager::record_helper(
                        None,
                        LogLevel::Error,
                        &format!("the record of the exception routes cannot be kept: {error}"),
                    );
                }
            }
        }
    }

    fn forget(&self, record: &OperationRecord) {
        match record {
            OperationRecord::Session(record) => {
                if let Err(error) = self.sessions.delete(&record.session.to_string()) {
                    LogManager::record_helper(
                        Some(record.session),
                        LogLevel::Error,
                        &format!("the record of the session cannot be removed: {error}"),
                    );
                }
            }
            OperationRecord::TunnelSettings(record) => {
                let forgotten =
                    self.change_state(|state| state.forget_tunnel_settings(record.session));
                if let Err(error) = forgotten {
                    LogManager::record_helper(
                        Some(record.session),
                        LogLevel::Error,
                        &format!("the record of the tunnel settings cannot be removed: {error}"),
                    );
                }
            }
            OperationRecord::ExceptionRoutes(_) => {
                let forgotten = self.change_state(|state| state.exception_routes = None);
                if let Err(error) = forgotten {
                    LogManager::record_helper(
                        None,
                        LogLevel::Error,
                        &format!("the record of the exception routes cannot be removed: {error}"),
                    );
                }
            }
        }
    }

    /// A record in the state file that cannot be read is not written again.
    fn change_state(&self, change: impl FnOnce(&mut State)) -> io::Result<()> {
        let (mut state, _) = read_state(&self.folder);
        change(&mut state);
        write_state(&self.folder, &state)
    }
}

/// The records the state file holds.
#[derive(Default, Serialize)]
struct State {
    tunnel_settings: Vec<TunnelSettingsRecord>,
    exception_routes: Option<ExceptionRoutesRecord>,
}

impl State {
    fn forget_tunnel_settings(&mut self, session: SessionId) {
        self.tunnel_settings
            .retain(|record| record.session.0 != session.0);
    }
}

/// The state file as it is read first: every record still as it is written, so that one that
/// cannot be read does not keep the others from being read.
#[derive(Deserialize)]
struct WrittenState {
    #[serde(default)]
    tunnel_settings: Vec<Value>,
    exception_routes: Option<Value>,
}

/// The records in the state file in `folder`, and a line for each thing that could not be read:
/// the file, or one record in it. A file that is not there holds no records.
fn read_state(folder: &Path) -> (State, Vec<String>) {
    let file = folder.join(STATE_FILE);
    let mut state = State::default();
    let written = match fs::read(&file) {
        Ok(written) => written,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return (state, Vec::new()),
        Err(error) => {
            let line = format!("the record file {} cannot be read: {error}", file.display());
            return (state, vec![line]);
        }
    };
    let Ok(written) = serde_json::from_slice::<WrittenState>(&written) else {
        let line = format!(
            "the record file {} does not have the expected form",
            file.display()
        );
        return (state, vec![line]);
    };
    let mut unreadable = Vec::new();
    for record in written.tunnel_settings {
        match serde_json::from_value(record) {
            Ok(record) => state.tunnel_settings.push(record),
            Err(_) => unreadable.push(format!(
                "a record of tunnel settings in {} cannot be read",
                file.display()
            )),
        }
    }
    if let Some(record) = written.exception_routes {
        match serde_json::from_value::<ExceptionRoutesRecord>(record) {
            Ok(record) => {
                if record.unreadable > 0 {
                    unreadable.push(format!(
                        "{} exception routes in {} cannot be read",
                        record.unreadable,
                        file.display()
                    ));
                }
                state.exception_routes = Some(record);
            }
            Err(_) => unreadable.push(format!(
                "the record of the exception routes in {} cannot be read",
                file.display()
            )),
        }
    }
    (state, unreadable)
}

/// Writes the state file in `folder` as a whole: under another name first, then in place of the
/// file before, so that a Helper that ends meanwhile leaves the file before or the new one.
fn write_state(folder: &Path, state: &State) -> io::Result<()> {
    let draft = folder.join(STATE_DRAFT);
    fs::write(&draft, serde_json::to_vec(state)?)?;
    fs::rename(draft, folder.join(STATE_FILE))
}

#[cfg(test)]
mod tests;
