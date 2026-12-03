mod destination;

use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::sync::mpsc::Sender;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fvm_common_base::log::{self, Entry, LogFolder};
use fvm_common_base::protocol::{LogLevel, LogLine, LogSource, SessionId};

use self::destination::Destination;

/// The time between two passes that delete the days kept too long.
const DISCARD_PERIOD: Duration = Duration::from_hours(24);

static SYSTEM: LazyLock<Mutex<<LogManager as Destination>::SystemLog>> =
    LazyLock::new(|| Mutex::new(LogManager::open_system_log()));
static RECORDER: Mutex<Option<Recorder>> = Mutex::new(None);

thread_local! {
    /// Whether this thread holds the recorder.
    static RECORDING: Cell<bool> = const { Cell::new(false) };
}

/// The level of a line in the OS log.
#[derive(Clone, Copy)]
pub enum SystemLogLevel {
    Info,
    Notice,
    Error,
    Fault,
}

/// The Helper's logs. Every feature records through it; it does not depend on the main service.
pub struct LogManager;

impl LogManager {
    /// Makes the logs ready for lines to be recorded in the Helper's log folder, and starts the
    /// passes that delete the days kept too long: one now and one after every `DISCARD_PERIOD`.
    /// The Helper calls it once.
    ///
    /// # Panics
    ///
    /// Panics if the system does not say where the Helper's log folder is, or a thread panicked
    /// while it recorded.
    pub fn init() {
        *recorder() = Some(Recorder {
            folder: LogFolder::new(Self::log_folder()),
            subscriber: None,
        });
        thread::spawn(|| {
            loop {
                let time = now();
                ready(&mut recorder()).discard_old(time);
                thread::sleep(DISCARD_PERIOD);
            }
        });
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

    /// Records a line in the OS log, and in the log folder once the logs are made ready unless this
    /// thread is recording a line there.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked while it recorded.
    pub fn record_system(level: SystemLogLevel, text: &str) {
        Self::write_system_log(
            &SYSTEM.lock().expect("no thread panicked while it recorded"),
            level,
            text,
        );
        if !RECORDING.get()
            && let Some(recorder) = recorder().as_mut()
        {
            recorder.system(now(), level, text);
        }
    }

    /// Puts the lines about sessions that are recorded from now on into `queue`, in place of the
    /// queue given before.
    ///
    /// # Panics
    ///
    /// Panics if the logs were not made ready, or a thread panicked while it recorded.
    pub fn subscribe<T: From<LogLine> + Send + 'static>(queue: Sender<T>) {
        ready(&mut recorder()).subscribe(queue);
    }
}

fn recorder() -> Recording {
    let guard = RECORDER
        .lock()
        .expect("no thread panicked while it recorded");
    RECORDING.set(true);
    Recording(guard)
}

/// The recorder while this thread holds it.
struct Recording(MutexGuard<'static, Option<Recorder>>);

impl Deref for Recording {
    type Target = Option<Recorder>;

    fn deref(&self) -> &Option<Recorder> {
        &self.0
    }
}

impl DerefMut for Recording {
    fn deref_mut(&mut self) -> &mut Option<Recorder> {
        &mut self.0
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        RECORDING.set(false);
    }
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

/// A queue the lines about sessions are put into.
trait Subscriber: Send {
    /// Puts one line in, and says whether the queue is still there.
    fn put(&self, line: LogLine) -> bool;
}

impl<T: From<LogLine> + Send> Subscriber for Sender<T> {
    fn put(&self, line: LogLine) -> bool {
        self.send(T::from(line)).is_ok()
    }
}

struct Recorder {
    folder: LogFolder,
    subscriber: Option<Box<dyn Subscriber>>,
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
        self.folder.discard_old(time, &log::system_zone());
    }

    fn subscribe<T: From<LogLine> + Send + 'static>(&mut self, queue: Sender<T>) {
        self.subscriber = Some(Box::new(queue));
    }

    /// Writes the line to the log folder and hands a line about a session to the subscriber. A
    /// line that cannot be written is left out of the log folder.
    fn record(&mut self, entry: &Entry<'_>) {
        let _ = self.folder.append(entry, &log::system_zone());
        if let (Some(session), Some(subscriber)) = (entry.session, &self.subscriber) {
            let line = LogLine {
                time: entry.time,
                session,
                source: entry.source,
                level: entry.level,
                text: entry.text.to_owned(),
            };
            if !subscriber.put(line) {
                self.subscriber = None;
            }
        }
    }
}

#[cfg(test)]
mod tests;
