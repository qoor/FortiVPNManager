mod record_storage;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};

use fvm_common_base::protocol::LogLevel;
use fvm_system_log::LogManager;
use fvm_system_protocol::service::{ExceptionRoutesRecord, ServiceClient, ServiceMessage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use self::record_storage::RecordStorage;

const STATE_FILE: &str = "helper_state.json";
/// Written in full, then renamed over the state file.
const STATE_DRAFT: &str = "helper_state.json.tmp";

/// One piece of work for the operation state manager.
pub enum OperationStateWork {
    /// Report what an earlier Helper left behind.
    CheckLeftovers,
    /// Write the record of something a feature created.
    Save(OperationRecord),
    Stop,
}

/// What the Helper writes down so that a later Helper can clean up after it.
pub enum OperationRecord {
    ExceptionRoutes(ExceptionRoutesRecord),
}

/// The records a Helper leaves for a later one in the state file, and what an earlier one left for
/// this one.
pub struct OperationStateManager {
    service: ServiceClient,
    queue: Sender<OperationStateWork>,
    work: Mutex<Receiver<OperationStateWork>>,
    folder: PathBuf,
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
            folder: Self::record_folder(),
        }
    }

    /// Makes what the manager needs before it can run: the folder the state file is in. Without
    /// the folder the manager still runs, and the records that go to the state file are not kept.
    ///
    /// # Panics
    ///
    /// Panics if the folder cannot be made and the logs were not made ready.
    pub fn init(&self) {
        if let Err(error) = Self::make_record_folder(&self.folder) {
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
        self.report_state();
        self.service.push(ServiceMessage::LeftoverCheckFinished);
    }

    fn report_state(&self) {
        let (state, unreadable) = read_state(&self.folder);
        for line in &unreadable {
            LogManager::record_helper(None, LogLevel::Error, line);
        }
        if let Some(record) = state.exception_routes {
            self.service
                .push(ServiceMessage::LeftoverExceptionRoutesFound(record));
        }
    }

    fn save(&self, record: OperationRecord) {
        let OperationRecord::ExceptionRoutes(record) = record;
        let saved = self.change_state(|state| state.exception_routes = Some(record));
        if let Err(error) = saved {
            LogManager::record_helper(
                None,
                LogLevel::Error,
                &format!("the record of the exception routes cannot be kept: {error}"),
            );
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
    exception_routes: Option<ExceptionRoutesRecord>,
}

/// The state file as it is read first: every record still as it is written, so that one that
/// cannot be read does not keep the others from being read.
#[derive(Deserialize)]
struct WrittenState {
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
