use std::ops::Deref;
use std::process;
use std::sync::mpsc::TryRecvError;

use super::*;

/// An empty folder for one test, deleted when the test ends.
struct TestFolder(PathBuf);

impl TestFolder {
    fn new(test: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("fvm-system-service-test-{}-{test}", process::id()));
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

/// A manager that keeps its state file in `folder` and its records of sessions under a name of
/// this test run, with the queue it reports to.
fn manager(folder: &Path, test: &str) -> (OperationStateManager, Receiver<ServiceMessage>) {
    let (sender, reported) = mpsc::channel();
    let (queue, work) = mpsc::channel();
    let manager = OperationStateManager {
        service: ServiceClient::new(sender),
        queue,
        work: Mutex::new(work),
        folder: folder.to_owned(),
        sessions: SecretStore::new(&format!("fvm-system-service-test-{}-{test}", process::id())),
    };
    (manager, reported)
}

fn session(session: u64) -> OperationRecord {
    OperationRecord::Session(SessionRecord {
        session: SessionId(session),
    })
}

fn tunnel_settings(session: u64) -> OperationRecord {
    OperationRecord::TunnelSettings(TunnelSettingsRecord {
        session: SessionId(session),
    })
}

fn exception_routes() -> OperationRecord {
    OperationRecord::ExceptionRoutes(ExceptionRoutesRecord {})
}

/// What is in the queue, each message as a short name with its session.
fn taken(reported: &Receiver<ServiceMessage>) -> Vec<String> {
    let mut taken = Vec::new();
    loop {
        match reported.try_recv() {
            Ok(ServiceMessage::LeftoverSessionFound(record)) => {
                taken.push(format!("session {}", record.session.0));
            }
            Ok(ServiceMessage::LeftoverTunnelSettingsFound(record)) => {
                taken.push(format!("tunnel settings {}", record.session.0));
            }
            Ok(ServiceMessage::LeftoverExceptionRoutesFound(_)) => {
                taken.push("exception routes".to_owned());
            }
            Ok(ServiceMessage::LeftoverCheckFinished) => taken.push("finished".to_owned()),
            Ok(_) => taken.push("another message".to_owned()),
            Err(TryRecvError::Empty) => return taken,
            Err(TryRecvError::Disconnected) => panic!("the manager holds the queue's other end"),
        }
    }
}

/// What a later Helper reports of the state file in `folder`.
fn reported_later(folder: &Path, test: &str) -> Vec<String> {
    let (later, reported) = manager(folder, test);
    later.report_state();
    taken(&reported)
}

#[test]
fn the_records_in_the_state_file_are_reported_to_a_later_helper() {
    let folder = TestFolder::new("reported");
    let (earlier, reported) = manager(&folder, "reported");
    earlier.save(tunnel_settings(42));
    earlier.save(exception_routes());
    earlier.save(tunnel_settings(43));
    assert_eq!(taken(&reported), [""; 0]);

    assert_eq!(
        reported_later(&folder, "reported"),
        [
            "tunnel settings 42",
            "tunnel settings 43",
            "exception routes"
        ]
    );
    assert_eq!(
        reported_later(&folder, "reported"),
        [
            "tunnel settings 42",
            "tunnel settings 43",
            "exception routes"
        ]
    );
}

#[test]
fn a_record_that_was_forgotten_is_not_reported() {
    let folder = TestFolder::new("forgotten");
    let (earlier, _reported) = manager(&folder, "forgotten");
    earlier.save(tunnel_settings(42));
    earlier.save(tunnel_settings(43));
    earlier.save(exception_routes());

    earlier.forget(&tunnel_settings(42));
    assert_eq!(
        reported_later(&folder, "forgotten"),
        ["tunnel settings 43", "exception routes"]
    );
    earlier.forget(&exception_routes());
    assert_eq!(reported_later(&folder, "forgotten"), ["tunnel settings 43"]);
    earlier.forget(&tunnel_settings(43));
    assert_eq!(reported_later(&folder, "forgotten"), [""; 0]);
}

#[test]
fn forgetting_a_record_that_is_not_kept_leaves_the_others() {
    let folder = TestFolder::new("not-kept");
    let (earlier, _reported) = manager(&folder, "not-kept");
    earlier.forget(&tunnel_settings(42));
    earlier.forget(&exception_routes());
    assert_eq!(reported_later(&folder, "not-kept"), [""; 0]);

    earlier.save(tunnel_settings(43));
    earlier.forget(&tunnel_settings(42));
    assert_eq!(reported_later(&folder, "not-kept"), ["tunnel settings 43"]);
}

#[test]
fn a_record_saved_again_takes_the_place_of_the_one_before() {
    let folder = TestFolder::new("again");
    let (earlier, _reported) = manager(&folder, "again");
    earlier.save(tunnel_settings(42));
    earlier.save(tunnel_settings(43));
    earlier.save(exception_routes());
    earlier.save(tunnel_settings(42));
    earlier.save(exception_routes());

    assert_eq!(
        reported_later(&folder, "again"),
        [
            "tunnel settings 43",
            "tunnel settings 42",
            "exception routes"
        ]
    );
}

#[test]
fn a_folder_without_a_state_file_holds_no_records() {
    let folder = TestFolder::new("no-file");
    let (state, unreadable) = read_state(&folder);
    assert!(state.tunnel_settings.is_empty());
    assert!(state.exception_routes.is_none());
    assert_eq!(unreadable, [""; 0]);
    assert_eq!(reported_later(&folder, "no-file"), [""; 0]);
}

#[test]
fn a_record_that_cannot_be_read_is_left_out_and_the_others_are_used() {
    let folder = TestFolder::new("one-unreadable");
    fs::write(
        folder.join(STATE_FILE),
        r#"{"tunnel_settings":[{"session":42},{"session":"43"},{},{"session":44}],"exception_routes":7}"#,
    )
    .unwrap();

    let (state, unreadable) = read_state(&folder);
    let sessions: Vec<u64> = state
        .tunnel_settings
        .iter()
        .map(|record| record.session.0)
        .collect();
    assert_eq!(sessions, [42, 44]);
    assert!(state.exception_routes.is_none());
    assert_eq!(unreadable.len(), 3);

    fs::write(
        folder.join(STATE_FILE),
        r#"{"tunnel_settings":[{"session":"42"}],"exception_routes":{}}"#,
    )
    .unwrap();
    let (state, unreadable) = read_state(&folder);
    assert!(state.tunnel_settings.is_empty());
    assert!(state.exception_routes.is_some());
    assert_eq!(unreadable.len(), 1);
}

#[test]
fn a_record_with_values_this_build_does_not_know_is_read() {
    let folder = TestFolder::new("later-build");
    fs::write(
        folder.join(STATE_FILE),
        r#"{"later":[1],"tunnel_settings":[{"session":42,"later":true}],"exception_routes":{"later":"x"}}"#,
    )
    .unwrap();

    let (_, unreadable) = read_state(&folder);
    assert_eq!(unreadable, [""; 0]);
    assert_eq!(
        reported_later(&folder, "later-build"),
        ["tunnel settings 42", "exception routes"]
    );
}

#[test]
fn a_state_file_without_a_kind_of_record_holds_none_of_that_kind() {
    let folder = TestFolder::new("kind-missing");
    for written in ["{}", r#"{"exception_routes":null}"#] {
        fs::write(folder.join(STATE_FILE), written).unwrap();
        let (state, unreadable) = read_state(&folder);
        assert!(state.tunnel_settings.is_empty());
        assert!(state.exception_routes.is_none());
        assert_eq!(unreadable, [""; 0]);
    }
}

#[test]
fn a_state_file_that_cannot_be_read_holds_no_records() {
    let folder = TestFolder::new("file-unreadable");
    for written in [
        "",
        "not json",
        r#"[{"session":42}]"#,
        r#"{"tunnel_settings":{"session":42}}"#,
        r#"{"tunnel_settings":[{"session":42}]"#,
    ] {
        fs::write(folder.join(STATE_FILE), written).unwrap();
        let (state, unreadable) = read_state(&folder);
        assert!(state.tunnel_settings.is_empty());
        assert!(state.exception_routes.is_none());
        assert_eq!(unreadable.len(), 1, "{written}");
    }

    fs::remove_file(folder.join(STATE_FILE)).unwrap();
    fs::create_dir(folder.join(STATE_FILE)).unwrap();
    let (state, unreadable) = read_state(&folder);
    assert!(state.tunnel_settings.is_empty());
    assert_eq!(unreadable.len(), 1);
}

#[test]
fn saving_over_a_state_file_that_cannot_be_read_keeps_the_new_record() {
    let folder = TestFolder::new("over-unreadable");
    fs::write(folder.join(STATE_FILE), "not json").unwrap();
    let (earlier, _reported) = manager(&folder, "over-unreadable");
    earlier.save(tunnel_settings(42));
    assert_eq!(
        reported_later(&folder, "over-unreadable"),
        ["tunnel settings 42"]
    );
}

#[test]
fn a_draft_left_behind_is_replaced() {
    let folder = TestFolder::new("draft");
    fs::write(folder.join(STATE_DRAFT), r#"{"tunnel_settings":[{"sess"#).unwrap();
    assert_eq!(reported_later(&folder, "draft"), [""; 0]);

    let (earlier, _reported) = manager(&folder, "draft");
    earlier.save(tunnel_settings(42));
    assert!(!folder.join(STATE_DRAFT).exists());
    assert_eq!(reported_later(&folder, "draft"), ["tunnel settings 42"]);
}

#[test]
fn the_state_file_is_not_written_where_there_is_no_folder() {
    let folder = TestFolder::new("no-folder");
    let file = folder.join("file");
    fs::write(&file, b"").unwrap();
    let state = State {
        tunnel_settings: Vec::new(),
        exception_routes: Some(ExceptionRoutesRecord {}),
    };

    assert!(write_state(&file, &state).is_err());
    assert!(write_state(&folder.join("missing"), &state).is_err());
}

#[test]
fn the_folder_of_the_state_file_is_made_before_the_manager_runs() {
    let folder = TestFolder::new("init");
    let records = folder.join("records");
    let (earlier, _reported) = manager(&records, "init");
    earlier.init();
    earlier.save(tunnel_settings(42));
    earlier.init();
    assert_eq!(reported_later(&records, "init"), ["tunnel settings 42"]);
}

#[test]
fn work_is_done_in_the_order_it_was_put_in_until_the_manager_is_told_to_stop() {
    let folder = TestFolder::new("run");
    let (earlier, _reported) = manager(&folder, "run");
    earlier.push(OperationStateWork::Save(tunnel_settings(42)));
    earlier.push(OperationStateWork::Save(tunnel_settings(43)));
    earlier.push(OperationStateWork::Forget(tunnel_settings(42)));
    earlier.push(OperationStateWork::Save(exception_routes()));
    earlier.push(OperationStateWork::Stop);
    earlier.push(OperationStateWork::Save(tunnel_settings(44)));
    earlier.run();

    assert_eq!(
        reported_later(&folder, "run"),
        ["tunnel settings 43", "exception routes"]
    );
}

#[test]
#[ignore = "needs the OS secret store: root on macOS, a session that is not an SSH one on Windows"]
fn a_record_of_a_session_is_reported_until_it_is_forgotten() {
    let folder = TestFolder::new("sessions");
    let (earlier, _reported) = manager(&folder, "sessions");
    let check = || {
        let (later, reported) = manager(&folder, "sessions");
        later.push(OperationStateWork::CheckLeftovers);
        later.push(OperationStateWork::Stop);
        later.run();
        let mut taken = taken(&reported);
        let sessions = taken
            .iter()
            .filter(|name| name.starts_with("session"))
            .count();
        taken[..sessions].sort();
        taken
    };
    assert_eq!(check(), ["finished"]);

    earlier.save(session(42));
    earlier.save(tunnel_settings(42));
    earlier.save(session(43));
    earlier.save(session(42));
    assert_eq!(
        check(),
        ["session 42", "session 43", "tunnel settings 42", "finished"]
    );

    earlier.forget(&session(42));
    earlier.forget(&session(42));
    assert_eq!(check(), ["session 43", "tunnel settings 42", "finished"]);
    earlier.forget(&session(43));
    assert_eq!(check(), ["tunnel settings 42", "finished"]);
}
