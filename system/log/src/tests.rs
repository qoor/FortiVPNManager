use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;

use super::*;

const TIME: u64 = 1_795_943_405_161;

/// An empty folder for one test, deleted when the test ends.
struct TestFolder(PathBuf);

impl TestFolder {
    fn new(test: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("fvm-system-log-test-{}-{test}", std::process::id()));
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

fn recorder(root: &Path) -> Recorder {
    Recorder {
        folder: Some(LogFolder::new(root.to_owned())),
        subscriber: None,
    }
}

/// What the one log file under `root` holds.
fn written(root: &Path) -> String {
    let mut found = vec![root.to_owned()];
    for _ in 0..4 {
        found = found
            .iter()
            .flat_map(|folder| fs::read_dir(folder).unwrap())
            .map(|entry| entry.unwrap().path())
            .collect();
    }
    assert_eq!(found.len(), 1);
    fs::read_to_string(&found[0]).unwrap()
}

/// The line the log folder writes for a line recorded at `TIME`.
fn line(level: LogLevel, source: LogSource, session: Option<u64>, text: &str) -> String {
    let entry = Entry {
        time: TIME,
        level,
        source,
        session: session.map(SessionId),
        text,
    };
    log::line(&entry, &log::system_zone()) + "\n"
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
fn a_line_of_openconnect_is_written_as_a_vpn_line_of_its_session() {
    let root = TestFolder::new("vpn");
    let mut log = recorder(&root);
    log.vpn(TIME, SessionId(7), LogLevel::Info, "a");
    log.vpn(TIME, SessionId(7), LogLevel::Error, "b");
    assert_eq!(
        written(&root),
        line(LogLevel::Info, LogSource::Vpn, Some(7), "a")
            + &line(LogLevel::Error, LogSource::Vpn, Some(7), "b")
    );
}

#[test]
fn a_line_of_the_helper_is_written_with_its_session_or_without_one() {
    let root = TestFolder::new("helper");
    let mut log = recorder(&root);
    log.helper(TIME, None, LogLevel::Info, "a");
    log.helper(TIME, Some(SessionId(7)), LogLevel::Error, "b");
    assert_eq!(
        written(&root),
        line(LogLevel::Info, LogSource::Helper, None, "a")
            + "\n\n"
            + &line(LogLevel::Error, LogSource::Helper, Some(7), "b")
    );
}

#[test]
fn a_line_for_the_os_log_is_written_as_a_line_of_the_helper_about_no_session() {
    let root = TestFolder::new("system");
    let mut log = recorder(&root);
    for (level, text) in [
        (SystemLogLevel::Info, "a"),
        (SystemLogLevel::Notice, "b"),
        (SystemLogLevel::Error, "c"),
        (SystemLogLevel::Fault, "d"),
    ] {
        log.system(TIME, level, text);
    }
    assert_eq!(
        written(&root),
        line(LogLevel::Info, LogSource::Helper, None, "a")
            + &line(LogLevel::Info, LogSource::Helper, None, "b")
            + &line(LogLevel::Error, LogSource::Helper, None, "c")
            + &line(LogLevel::Error, LogSource::Helper, None, "d")
    );
}

#[test]
fn the_days_kept_too_long_are_deleted_from_the_log_folder() {
    let root = TestFolder::new("discard");
    fs::create_dir_all(root.join("2000/01/01")).unwrap();
    recorder(&root).discard_old(TIME);
    assert!(!root.join("2000").exists());
}

#[test]
fn the_subscriber_gets_the_lines_about_sessions_recorded_after_it_asked() {
    let root = TestFolder::new("subscriber");
    let mut log = recorder(&root);
    log.vpn(TIME, SessionId(7), LogLevel::Info, "before");
    let lines = log.subscribe();
    log.vpn(TIME, SessionId(7), LogLevel::Error, "a");
    log.helper(TIME + 1, None, LogLevel::Info, "about no session");
    log.system(TIME + 2, SystemLogLevel::Error, "for the OS log");
    log.helper(TIME + 3, Some(SessionId(8)), LogLevel::Info, "b");
    assert_eq!(fields(&lines.try_recv().unwrap()), (TIME, 7, 1, 2, "a"));
    assert_eq!(fields(&lines.try_recv().unwrap()), (TIME + 3, 8, 2, 1, "b"));
    assert!(matches!(lines.try_recv(), Err(TryRecvError::Empty)));
}

#[test]
fn a_new_subscriber_takes_the_place_of_the_one_before() {
    let root = TestFolder::new("replaced");
    let mut log = recorder(&root);
    let first = log.subscribe();
    let second = log.subscribe();
    log.vpn(TIME, SessionId(7), LogLevel::Info, "a");
    assert!(matches!(first.try_recv(), Err(TryRecvError::Disconnected)));
    assert_eq!(fields(&second.try_recv().unwrap()), (TIME, 7, 1, 1, "a"));
}

#[test]
fn a_subscriber_that_is_gone_does_not_stop_the_recording() {
    let root = TestFolder::new("gone");
    let mut log = recorder(&root);
    drop(log.subscribe());
    log.vpn(TIME, SessionId(7), LogLevel::Info, "a");
    log.vpn(TIME, SessionId(7), LogLevel::Info, "b");
    assert_eq!(
        written(&root),
        line(LogLevel::Info, LogSource::Vpn, Some(7), "a")
            + &line(LogLevel::Info, LogSource::Vpn, Some(7), "b")
    );
}

#[test]
fn without_a_log_folder_the_subscriber_still_gets_the_lines() {
    let mut log = Recorder {
        folder: None,
        subscriber: None,
    };
    let lines = log.subscribe();
    log.vpn(TIME, SessionId(7), LogLevel::Info, "a");
    assert_eq!(fields(&lines.try_recv().unwrap()), (TIME, 7, 1, 1, "a"));
}
