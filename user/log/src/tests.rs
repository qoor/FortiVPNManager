use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;

use super::*;

const TIME: u64 = 1_795_943_405_161;
/// The last time within the calendar, in milliseconds since the start of 1970.
const LAST_TIME: u64 = 253_402_207_200_000;

/// An empty folder for one test, deleted when the test ends.
struct TestFolder(PathBuf);

impl TestFolder {
    fn new(test: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("fvm-user-log-test-{}-{test}", std::process::id()));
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

/// The one log file under `root`.
fn file(root: &Path) -> PathBuf {
    let mut found = vec![root.to_owned()];
    for _ in 0..4 {
        found = found
            .iter()
            .flat_map(|folder| fs::read_dir(folder).unwrap())
            .map(|entry| entry.unwrap().path())
            .collect();
    }
    assert_eq!(found.len(), 1);
    found.remove(0)
}

fn written(root: &Path) -> String {
    fs::read_to_string(file(root)).unwrap()
}

/// The line the log folder writes for a recorded line.
fn line(time: u64, level: LogLevel, source: LogSource, session: u64, text: &str) -> String {
    let entry = Entry {
        time,
        level,
        source,
        session: Some(SessionId(session)),
        text,
    };
    log::line(&entry, &log::system_zone()) + "\n"
}

fn sent(time: u64, session: u64, source: LogSource, level: LogLevel, text: &str) -> LogLine {
    LogLine {
        time,
        session: SessionId(session),
        source,
        level,
        text: text.to_owned(),
    }
}

fn fields(line: &LogLine) -> (u64, u64, u8, u8, &str) {
    (
        line.time,
        line.session.0,
        line.source.into(),
        line.level.into(),
        &line.text,
    )
}

#[test]
fn a_line_of_the_app_is_written_as_an_app_line_of_its_session() {
    let root = TestFolder::new("app");
    let mut log = Recorder::new(root.to_path_buf());
    log.app(TIME, SessionId(7), LogLevel::Info, "a");
    log.app(TIME, SessionId(7), LogLevel::Error, "b");
    assert_eq!(
        written(&root),
        line(TIME, LogLevel::Info, LogSource::App, 7, "a")
            + &line(TIME, LogLevel::Error, LogSource::App, 7, "b")
    );
}

#[test]
fn a_line_of_the_helper_is_written_as_it_was_sent() {
    let root = TestFolder::new("helper");
    let mut log = Recorder::new(root.to_path_buf());
    log.app(TIME, SessionId(7), LogLevel::Info, "a");
    log.helper(
        TIME + 5,
        sent(TIME, 7, LogSource::Vpn, LogLevel::Error, "b"),
    );
    log.helper(
        TIME + 5,
        sent(TIME + 1, 8, LogSource::Helper, LogLevel::Info, "c"),
    );
    assert_eq!(
        written(&root),
        line(TIME, LogLevel::Info, LogSource::App, 7, "a")
            + &line(TIME, LogLevel::Error, LogSource::Vpn, 7, "b")
            + "\n\n"
            + &line(TIME + 1, LogLevel::Info, LogSource::Helper, 8, "c")
    );
}

#[test]
fn a_line_of_the_helper_at_the_last_time_of_the_calendar_is_written() {
    let root = TestFolder::new("last");
    let mut log = Recorder::new(root.to_path_buf());
    log.helper(
        TIME,
        sent(LAST_TIME, 7, LogSource::Vpn, LogLevel::Info, "a"),
    );
    assert_eq!(
        written(&root),
        line(LAST_TIME, LogLevel::Info, LogSource::Vpn, 7, "a")
    );
}

#[test]
fn a_line_of_the_helper_beyond_the_calendar_is_dropped_for_an_error_line() {
    let root = TestFolder::new("beyond");
    let mut log = Recorder::new(root.to_path_buf());
    let lines = log.subscribe();
    log.helper(
        TIME,
        sent(LAST_TIME + 1, 7, LogSource::Vpn, LogLevel::Info, "a"),
    );
    log.helper(TIME, sent(u64::MAX, 7, LogSource::Vpn, LogLevel::Info, "b"));
    let first = format!(
        "Dropped a Helper log line whose time is out of range: {}",
        LAST_TIME + 1
    );
    let second = format!(
        "Dropped a Helper log line whose time is out of range: {}",
        u64::MAX
    );
    assert_eq!(
        written(&root),
        line(TIME, LogLevel::Error, LogSource::App, 7, &first)
            + &line(TIME, LogLevel::Error, LogSource::App, 7, &second)
    );
    assert_eq!(fields(&lines.try_recv().unwrap()), (TIME, 7, 3, 2, &*first));
    assert_eq!(
        fields(&lines.try_recv().unwrap()),
        (TIME, 7, 3, 2, &*second)
    );
    assert!(matches!(lines.try_recv(), Err(TryRecvError::Empty)));
}

#[cfg(unix)]
#[test]
fn a_log_file_is_for_its_owner_alone() {
    use std::os::unix::fs::PermissionsExt;

    let root = TestFolder::new("private");
    let mut log = Recorder::new(root.to_path_buf());
    log.app(TIME, SessionId(7), LogLevel::Info, "a");
    let mode = fs::metadata(file(&root)).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn the_days_kept_too_long_are_deleted_from_the_log_folder() {
    let root = TestFolder::new("discard");
    fs::create_dir_all(root.join("2000/01/01")).unwrap();
    Recorder::new(root.to_path_buf()).discard_old(TIME);
    assert!(!root.join("2000").exists());
}

#[test]
fn the_subscriber_gets_the_lines_recorded_after_it_asked() {
    let root = TestFolder::new("subscriber");
    let mut log = Recorder::new(root.to_path_buf());
    log.app(TIME, SessionId(7), LogLevel::Info, "before");
    let lines = log.subscribe();
    log.app(TIME, SessionId(7), LogLevel::Error, "a");
    log.helper(
        TIME + 5,
        sent(TIME + 1, 8, LogSource::Vpn, LogLevel::Info, "b"),
    );
    assert_eq!(fields(&lines.try_recv().unwrap()), (TIME, 7, 3, 2, "a"));
    assert_eq!(fields(&lines.try_recv().unwrap()), (TIME + 1, 8, 1, 1, "b"));
    assert!(matches!(lines.try_recv(), Err(TryRecvError::Empty)));
}

#[test]
fn a_new_subscriber_takes_the_place_of_the_one_before() {
    let root = TestFolder::new("replaced");
    let mut log = Recorder::new(root.to_path_buf());
    let first = log.subscribe();
    let second = log.subscribe();
    log.app(TIME, SessionId(7), LogLevel::Info, "a");
    assert!(matches!(first.try_recv(), Err(TryRecvError::Disconnected)));
    assert_eq!(fields(&second.try_recv().unwrap()), (TIME, 7, 3, 1, "a"));
}

#[test]
fn a_subscriber_that_is_gone_does_not_stop_the_recording() {
    let root = TestFolder::new("gone");
    let mut log = Recorder::new(root.to_path_buf());
    drop(log.subscribe());
    log.app(TIME, SessionId(7), LogLevel::Info, "a");
    log.app(TIME, SessionId(7), LogLevel::Info, "b");
    assert_eq!(
        written(&root),
        line(TIME, LogLevel::Info, LogSource::App, 7, "a")
            + &line(TIME, LogLevel::Info, LogSource::App, 7, "b")
    );
}
