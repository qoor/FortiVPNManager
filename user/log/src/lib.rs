use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fvm_common_base::log::{self, Entry, LogFolder};
use fvm_common_base::protocol::{LogLevel, LogLine, LogSource, SessionId};
use fvm_common_os_api::folders;
use fvm_common_os_api::system_log::{Level, SystemLog};
use jiff::Timestamp;

/// The time between two passes that delete the days kept too long.
const DISCARD_PERIOD: Duration = Duration::from_hours(24);

static SYSTEM: LazyLock<Mutex<SystemLog>> = LazyLock::new(|| Mutex::new(SystemLog::app()));
static RECORDER: Mutex<Option<Recorder>> = Mutex::new(None);

/// The level of a line in the OS log.
#[derive(Clone, Copy)]
pub enum SystemLogLevel {
    Info,
    Notice,
    Error,
}

/// The app's logs. Every feature records through it; it does not depend on the main service.
pub struct LogManager;

impl LogManager {
    /// Makes the logs ready for lines to be recorded in the app's log folder, and starts the passes
    /// that delete the days kept too long: one now and one after every `DISCARD_PERIOD`. The app
    /// calls it once.
    ///
    /// # Panics
    ///
    /// Panics if the system does not say where the app's log folder is, or a thread panicked while
    /// it recorded.
    pub fn init() {
        *recorder() = Some(Recorder::new(folders::app_logs()));
        thread::spawn(|| {
            loop {
                let time = now();
                ready(&mut recorder()).discard_old(time);
                thread::sleep(DISCARD_PERIOD);
            }
        });
    }

    /// Records a line the Helper sent on the log channel, with the time and the session it came
    /// with. A line whose time is beyond the calendar is dropped, and an error line about its
    /// session is recorded in its place.
    ///
    /// # Panics
    ///
    /// Panics if the logs were not made ready, or a thread panicked while it recorded.
    pub fn record_helper(line: LogLine) {
        ready(&mut recorder()).helper(now(), line);
    }

    /// Records a line the app writes about a session.
    ///
    /// # Panics
    ///
    /// Panics if the logs were not made ready, or a thread panicked while it recorded.
    pub fn record_app(session: SessionId, level: LogLevel, text: &str) {
        ready(&mut recorder()).app(now(), session, level, text);
    }

    /// Records a line in the OS log.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked while it recorded.
    pub fn record_system(level: SystemLogLevel, text: &str) {
        let level = match level {
            SystemLogLevel::Info => Level::Info,
            SystemLogLevel::Notice => Level::Notice,
            SystemLogLevel::Error => Level::Error,
        };
        SYSTEM
            .lock()
            .expect("no thread panicked while it recorded")
            .write(level, text);
    }

    /// Gives the lines recorded from now on to the caller, in place of the one that asked before.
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

/// Whether `time`, in milliseconds since the start of 1970, is within the calendar.
fn in_calendar(time: u64) -> bool {
    i64::try_from(time)
        .ok()
        .and_then(|time| Timestamp::from_millisecond(time).ok())
        .is_some()
}

struct Recorder {
    folder: LogFolder,
    subscriber: Option<Sender<LogLine>>,
}

impl Recorder {
    fn new(root: PathBuf) -> Self {
        #[cfg(unix)]
        let folder = LogFolder::private(root);
        #[cfg(windows)]
        let folder = LogFolder::new(root);
        Self {
            folder,
            subscriber: None,
        }
    }

    fn helper(&mut self, now: u64, line: LogLine) {
        if in_calendar(line.time) {
            self.record(line);
        } else {
            let text = format!(
                "Dropped a Helper log line whose time is out of range: {}",
                line.time
            );
            self.app(now, line.session, LogLevel::Error, &text);
        }
    }

    fn app(&mut self, time: u64, session: SessionId, level: LogLevel, text: &str) {
        self.record(LogLine {
            time,
            session,
            source: LogSource::App,
            level,
            text: text.to_owned(),
        });
    }

    fn discard_old(&self, time: u64) {
        self.folder.discard_old(time, &log::system_zone());
    }

    fn subscribe(&mut self) -> Receiver<LogLine> {
        let (queue, lines) = mpsc::channel();
        self.subscriber = Some(queue);
        lines
    }

    /// Writes the line to the log folder and hands it to the subscriber. A line that cannot be
    /// written is left out of the log folder.
    fn record(&mut self, line: LogLine) {
        let entry = Entry {
            time: line.time,
            level: line.level,
            source: line.source,
            session: Some(line.session),
            text: &line.text,
        };
        let _ = self.folder.append(&entry, &log::system_zone());
        if let Some(subscriber) = &self.subscriber
            && subscriber.send(line).is_err()
        {
            self.subscriber = None;
        }
    }
}

#[cfg(test)]
mod tests;
