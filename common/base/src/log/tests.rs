use std::ops::Deref;

use jiff::tz;

use super::*;

fn zone() -> TimeZone {
    TimeZone::fixed(tz::offset(9))
}

fn at(time: &str) -> u64 {
    let time: Timestamp = time.parse().unwrap();
    u64::try_from(time.as_millisecond()).unwrap()
}

fn entry<'a>(time: &str, session: Option<u64>, text: &'a str) -> Entry<'a> {
    Entry {
        time: at(time),
        level: LogLevel::Info,
        source: LogSource::Vpn,
        session: session.map(SessionId),
        text,
    }
}

/// An empty folder for one test, deleted when the test ends.
struct TestFolder(PathBuf);

impl TestFolder {
    fn new(test: &str) -> Self {
        let root = std::env::temp_dir().join(format!("fvm-log-test-{}-{test}", std::process::id()));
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

#[cfg(unix)]
fn link(from: &Path, to: &Path) {
    std::os::unix::fs::symlink(to, from).unwrap();
}

#[cfg(windows)]
fn link(from: &Path, to: &Path) {
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([from, to])
        .status()
        .unwrap();
    assert!(made.success());
}

#[test]
fn a_line_has_its_time_level_source_session_and_text() {
    assert_eq!(
        line(
            &entry("2026-11-29T09:10:05.161Z", Some(123_456_789), "Connected"),
            &zone()
        ),
        "2026-11-29T18:10:05.161+09:00 [info] [vpn] 0123456789 Connected"
    );
    assert_eq!(
        line(
            &Entry {
                time: at("2026-11-29T15:00:00Z"),
                level: LogLevel::Error,
                source: LogSource::Helper,
                session: None,
                text: "the log file cannot be written",
            },
            &zone()
        ),
        "2026-11-30T00:00:00.000+09:00 [error] [helper] the log file cannot be written"
    );
    assert_eq!(
        line(
            &Entry {
                time: at("2026-11-29T09:10:05.161Z"),
                level: LogLevel::Info,
                source: LogSource::App,
                session: Some(SessionId(123_456_789)),
                text: "Connecting",
            },
            &zone()
        ),
        "2026-11-29T18:10:05.161+09:00 [info] [app] 0123456789 Connecting"
    );
}

#[test]
fn a_line_goes_to_the_file_of_its_day_and_hour() {
    let root = TestFolder::new("hour");
    let mut log = LogFolder::new(root.to_owned());
    for (time, text) in [
        ("2026-11-29T09:10:05Z", "a"),
        ("2026-11-29T09:59:59.999Z", "b"),
        ("2026-11-29T10:00:00Z", "c"),
        ("2026-11-29T15:00:00Z", "d"),
    ] {
        assert!(log.append(&entry(time, None, text), &zone()).is_ok());
    }
    assert_eq!(
        fs::read_to_string(root.join("2026/11/29/2026-11-29_18.log")).unwrap(),
        "2026-11-29T18:10:05.000+09:00 [info] [vpn] a\n\
         2026-11-29T18:59:59.999+09:00 [info] [vpn] b\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("2026/11/29/2026-11-29_19.log")).unwrap(),
        "2026-11-29T19:00:00.000+09:00 [info] [vpn] c\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("2026/11/30/2026-11-30_00.log")).unwrap(),
        "2026-11-30T00:00:00.000+09:00 [info] [vpn] d\n"
    );
}

#[test]
fn the_log_folder_is_made_when_it_is_not_there() {
    let root = TestFolder::new("made");
    let mut log = LogFolder::new(root.join("logs"));
    assert!(
        log.append(&entry("2026-11-29T09:00:01Z", None, "a"), &zone())
            .is_ok()
    );
    assert_eq!(
        fs::read_to_string(root.join("logs/2026/11/29/2026-11-29_18.log")).unwrap(),
        "2026-11-29T18:00:01.000+09:00 [info] [vpn] a\n"
    );
}

#[test]
fn the_first_line_of_a_session_comes_after_two_empty_lines() {
    let root = TestFolder::new("session");
    let mut log = LogFolder::new(root.to_owned());
    for (time, session, text) in [
        ("2026-11-29T09:00:01Z", Some(1), "a"),
        ("2026-11-29T09:00:02Z", Some(1), "b"),
        ("2026-11-29T09:00:03Z", Some(2), "c"),
        ("2026-11-29T09:00:04Z", None, "d"),
        ("2026-11-29T09:00:05Z", Some(1), "e"),
        ("2026-11-29T10:00:00Z", Some(3), "f"),
    ] {
        assert!(log.append(&entry(time, session, text), &zone()).is_ok());
    }
    assert_eq!(
        fs::read_to_string(root.join("2026/11/29/2026-11-29_18.log")).unwrap(),
        "2026-11-29T18:00:01.000+09:00 [info] [vpn] 0000000001 a\n\
         2026-11-29T18:00:02.000+09:00 [info] [vpn] 0000000001 b\n\
         \n\
         \n\
         2026-11-29T18:00:03.000+09:00 [info] [vpn] 0000000002 c\n\
         2026-11-29T18:00:04.000+09:00 [info] [vpn] d\n\
         2026-11-29T18:00:05.000+09:00 [info] [vpn] 0000000001 e\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("2026/11/29/2026-11-29_19.log")).unwrap(),
        "2026-11-29T19:00:00.000+09:00 [info] [vpn] 0000000003 f\n"
    );
}

#[test]
fn a_file_that_has_lines_is_added_to() {
    let root = TestFolder::new("added");
    let first = entry("2026-11-29T09:00:01Z", Some(1), "a");
    assert!(
        LogFolder::new(root.to_owned())
            .append(&first, &zone())
            .is_ok()
    );
    let second = entry("2026-11-29T09:00:02Z", Some(1), "b");
    assert!(
        LogFolder::new(root.to_owned())
            .append(&second, &zone())
            .is_ok()
    );
    assert_eq!(
        fs::read_to_string(root.join("2026/11/29/2026-11-29_18.log")).unwrap(),
        "2026-11-29T18:00:01.000+09:00 [info] [vpn] 0000000001 a\n\
         \n\
         \n\
         2026-11-29T18:00:02.000+09:00 [info] [vpn] 0000000001 b\n"
    );
}

#[test]
fn the_days_kept_too_long_are_deleted_when_asked() {
    let root = TestFolder::new("kept");
    for day in [
        "2025/12/31",
        "2026/04/10",
        "2026/05/28",
        "2026/05/29",
        "notes",
    ] {
        fs::create_dir_all(root.join(day)).unwrap();
        fs::write(root.join(day).join("kept.log"), "line\n").unwrap();
    }
    LogFolder::new(root.to_owned()).discard_old(at("2026-11-29T00:00:00Z"), &zone());
    for gone in ["2025", "2026/04", "2026/05/28"] {
        assert!(!root.join(gone).exists(), "{gone}");
    }
    for kept in ["2026/05/29/kept.log", "notes/kept.log"] {
        assert!(root.join(kept).exists(), "{kept}");
    }
}

#[test]
fn a_line_that_is_written_deletes_nothing() {
    let root = TestFolder::new("written");
    fs::create_dir_all(root.join("2025/12/31")).unwrap();
    let mut log = LogFolder::new(root.to_owned());
    for time in ["2026-11-29T00:00:00Z", "2026-11-29T15:00:00Z"] {
        assert!(log.append(&entry(time, None, "a"), &zone()).is_ok());
    }
    assert!(root.join("2025/12/31").exists());
}

#[test]
fn a_link_in_the_log_folder_is_not_followed_to_what_it_would_delete() {
    let outside = TestFolder::new("link-outside");
    let root = TestFolder::new("link");
    fs::create_dir_all(outside.join("01/15")).unwrap();
    link(&root.join("1999"), &outside);
    LogFolder::new(root.to_owned()).discard_old(at("2026-11-29T00:00:00Z"), &zone());
    assert!(outside.join("01/15").exists());
}
