use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fvm_common_base::log::{self, Entry, LogFolder};
use fvm_common_base::protocol::{LogLevel, LogLine, LogSource, SessionId};
use fvm_common_os_api::folders;
use fvm_common_os_api::system_log::SystemLog;

/// The level of a line in the OS log.
pub use fvm_common_os_api::system_log::Level as SystemLogLevel;

/// The time between two passes that delete the days kept too long.
const DISCARD_PERIOD: Duration = Duration::from_hours(24);

static SYSTEM: LazyLock<Mutex<SystemLog>> = LazyLock::new(|| Mutex::new(SystemLog::helper()));
static RECORDER: Mutex<Option<Recorder>> = Mutex::new(None);

/// The Helper's logs. Every feature records through it; it does not depend on the main service.
pub struct LogManager;

impl LogManager {
    /// Makes the logs ready for lines to be recorded, and starts the passes that delete the days
    /// kept too long: one now and one after every `DISCARD_PERIOD`. The Helper calls it once. A
    /// log folder whose place is not known does not stop the Helper.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked while it recorded.
    pub fn init() {
        let folder = match folders::helper_logs() {
            Ok(root) => Some(LogFolder::new(root)),
            Err(error) => {
                system(
                    SystemLogLevel::Error,
                    &format!("the place of the log folder is not known: {error}"),
                );
                None
            }
        };
        let kept = folder.is_some();
        *recorder() = Some(Recorder {
            folder,
            subscriber: None,
        });
        if kept {
            thread::spawn(|| {
                loop {
                    let time = now();
                    ready(&mut recorder()).discard_old(time);
                    thread::sleep(DISCARD_PERIOD);
                }
            });
        }
    }

    /// Records a line `OpenConnect` wrote for a session.
    ///
    /// # Panics
    ///
    /// Panics if the logs were not made ready, or a thread panicked while it recorded.
    pub fn record_vpn(session: SessionId, level: LogLevel, text: &str) {
        ready(&mut recorder()).vpn(now(), session, level, text);
    }

    /// Records a line the Helper writes, about a session or about itself.
    ///
    /// # Panics
    ///
    /// Panics if the logs were not made ready, or a thread panicked while it recorded.
    pub fn record_helper(session: Option<SessionId>, level: LogLevel, text: &str) {
        ready(&mut recorder()).helper(now(), session, level, text);
    }

    /// Records a line in the OS log, and in the log folder once the logs are made ready.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked while it recorded.
    pub fn record_system(level: SystemLogLevel, text: &str) {
        system(level, text);
        if let Some(recorder) = recorder().as_mut() {
            recorder.system(now(), level, text);
        }
    }

    /// Gives the lines about sessions that are recorded from now on to the caller, in place of the
    /// caller before.
    ///
    /// # Panics
    ///
    /// Panics if the logs were not made ready, or a thread panicked while it recorded.
    #[must_use]
    pub fn subscribe() -> Receiver<LogLine> {
        ready(&mut recorder()).subscribe()
    }
}

fn recorder() -> MutexGuard<'static, Option<Recorder>> {
    RECORDER
        .lock()
        .expect("no thread panicked while it recorded")
}

fn ready(recorder: &mut Option<Recorder>) -> &mut Recorder {
    recorder
        .as_mut()
        .expect("the logs are made ready before a line is recorded")
}

fn now() -> u64 {
    let since_1970 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is past 1970");
    u64::try_from(since_1970.as_millis()).expect("the time fits in milliseconds")
}

fn system(level: SystemLogLevel, text: &str) {
    SYSTEM
        .lock()
        .expect("no thread panicked while it wrote to the OS log")
        .write(level, text);
}

struct Recorder {
    folder: Option<LogFolder>,
    subscriber: Option<Sender<LogLine>>,
}

impl Recorder {
    fn vpn(&mut self, time: u64, session: SessionId, level: LogLevel, text: &str) {
        self.record(&Entry {
            time,
            level,
            source: LogSource::Vpn,
            session: Some(session),
            text,
        });
    }

    fn helper(&mut self, time: u64, session: Option<SessionId>, level: LogLevel, text: &str) {
        self.record(&Entry {
            time,
            level,
            source: LogSource::Helper,
            session,
            text,
        });
    }

    fn system(&mut self, time: u64, level: SystemLogLevel, text: &str) {
        let level = match level {
            SystemLogLevel::Info | SystemLogLevel::Notice => LogLevel::Info,
            SystemLogLevel::Error | SystemLogLevel::Fault => LogLevel::Error,
        };
        self.helper(time, None, level, text);
    }

    fn discard_old(&self, time: u64) {
        if let Some(folder) = &self.folder {
            folder.discard_old(time, &log::system_zone());
        }
    }

    fn subscribe(&mut self) -> Receiver<LogLine> {
        let (subscriber, lines) = mpsc::channel();
        self.subscriber = Some(subscriber);
        lines
    }

    /// Writes the line to the log folder and hands a line about a session to the subscriber. A
    /// line that cannot be written is left out of the log folder.
    fn record(&mut self, entry: &Entry<'_>) {
        if let Some(folder) = &mut self.folder {
            let _ = folder.append(entry, &log::system_zone());
        }
        if let (Some(session), Some(subscriber)) = (entry.session, &self.subscriber) {
            let line = LogLine {
                time: entry.time,
                session,
                source: entry.source,
                level: entry.level,
                text: entry.text.to_owned(),
            };
            if subscriber.send(line).is_err() {
                self.subscriber = None;
            }
        }
    }
}

#[cfg(test)]
mod tests;
