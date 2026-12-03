use std::net::Ipv4Addr;
use std::ops::Deref;
use std::process;
use std::sync::mpsc::TryRecvError;

use fvm_common_base::protocol::Ipv4Network;
use fvm_system_protocol::service::ExceptionRoute;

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

/// A manager that keeps its state file in `folder`, with the queue it reports to.
fn manager(folder: &Path) -> (OperationStateManager, Receiver<ServiceMessage>) {
    let (sender, reported) = mpsc::channel();
    let (queue, work) = mpsc::channel();
    let manager = OperationStateManager {
        service: ServiceClient::new(sender),
        queue,
        work: Mutex::new(work),
        folder: folder.to_owned(),
    };
    (manager, reported)
}

/// The record of exception routes to `destinations`.
fn exception_routes(destinations: &[&str]) -> OperationRecord {
    let routes = destinations
        .iter()
        .map(|destination| {
            let (address, prefix_length) = destination.split_once('/').unwrap();
            ExceptionRoute {
                destination: Ipv4Network::new(
                    address.parse().unwrap(),
                    prefix_length.parse().unwrap(),
                )
                .unwrap(),
                router: Ipv4Addr::new(10, 71, 161, 254),
                device: "en0".to_owned(),
            }
        })
        .collect();
    OperationRecord::ExceptionRoutes(ExceptionRoutesRecord {
        routes,
        unreadable: 0,
    })
}

/// What is in the queue, each message as a short name with what it carries.
fn taken(reported: &Receiver<ServiceMessage>) -> Vec<String> {
    let mut taken = Vec::new();
    loop {
        match reported.try_recv() {
            Ok(ServiceMessage::LeftoverExceptionRoutesFound(record)) => {
                let destinations: Vec<String> = record
                    .routes
                    .iter()
                    .map(|route| route.destination.to_string())
                    .collect();
                taken.push(format!("exception routes {destinations:?}"));
            }
            Ok(ServiceMessage::LeftoverCheckFinished) => taken.push("finished".to_owned()),
            Ok(_) => taken.push("another message".to_owned()),
            Err(TryRecvError::Empty) => return taken,
            Err(TryRecvError::Disconnected) => panic!("the manager holds the queue's other end"),
        }
    }
}

/// What a later Helper reports of the state file in `folder`.
fn reported_later(folder: &Path) -> Vec<String> {
    let (later, reported) = manager(folder);
    later.report_state();
    taken(&reported)
}

#[test]
fn the_records_in_the_state_file_are_reported_to_a_later_helper() {
    let folder = TestFolder::new("reported");
    let (earlier, reported) = manager(&folder);
    earlier.save(exception_routes(&["10.30.170.0/24", "10.30.161.16/32"]));
    assert_eq!(taken(&reported), [""; 0]);

    let later = [r#"exception routes ["10.30.170.0/24", "10.30.161.16/32"]"#];
    assert_eq!(reported_later(&folder), later);
    assert_eq!(reported_later(&folder), later);
}

#[test]
fn a_record_saved_again_takes_the_place_of_the_one_before() {
    let folder = TestFolder::new("again");
    let (earlier, _reported) = manager(&folder);
    earlier.save(exception_routes(&["10.30.170.0/24"]));
    earlier.save(exception_routes(&["10.30.161.16/32"]));

    assert_eq!(
        reported_later(&folder),
        [r#"exception routes ["10.30.161.16/32"]"#]
    );
}

#[test]
fn a_folder_without_a_state_file_holds_no_records() {
    let folder = TestFolder::new("no-file");
    let (state, unreadable) = read_state(&folder);
    assert!(state.exception_routes.is_none());
    assert_eq!(unreadable, [""; 0]);
    assert_eq!(reported_later(&folder), [""; 0]);
}

#[test]
fn a_record_that_cannot_be_read_is_left_out_with_a_line() {
    let folder = TestFolder::new("unreadable");
    fs::write(folder.join(STATE_FILE), r#"{"exception_routes":7}"#).unwrap();
    let (state, unreadable) = read_state(&folder);
    assert!(state.exception_routes.is_none());
    assert_eq!(unreadable.len(), 1);

    fs::write(folder.join(STATE_FILE), r#"{"exception_routes":{}}"#).unwrap();
    let (state, unreadable) = read_state(&folder);
    assert!(state.exception_routes.is_some());
    assert_eq!(unreadable, [""; 0]);
}

#[test]
fn an_exception_route_that_cannot_be_read_is_left_out_and_the_others_are_used() {
    let folder = TestFolder::new("route-unreadable");
    let route = |router: &str| {
        format!(
            r#"{{"destination":{{"address":"10.30.170.0","prefix_length":24}},"router":"{router}","device":"en0"}}"#
        )
    };
    fs::write(
        folder.join(STATE_FILE),
        format!(
            r#"{{"exception_routes":{{"routes":[{},{}]}}}}"#,
            route("10.71.161.254"),
            route("10.71.161.999")
        ),
    )
    .unwrap();

    let (state, unreadable) = read_state(&folder);
    assert_eq!(state.exception_routes.unwrap().routes.len(), 1);
    assert_eq!(unreadable.len(), 1);
}

#[test]
fn a_record_with_values_this_build_does_not_know_is_read() {
    let folder = TestFolder::new("later-build");
    fs::write(
        folder.join(STATE_FILE),
        r#"{"later":[1],"tunnel_settings":[{"session":42}],"exception_routes":{"later":"x"}}"#,
    )
    .unwrap();

    let (_, unreadable) = read_state(&folder);
    assert_eq!(unreadable, [""; 0]);
    assert_eq!(reported_later(&folder), ["exception routes []"]);
}

#[test]
fn a_state_file_without_a_kind_of_record_holds_none_of_that_kind() {
    let folder = TestFolder::new("kind-missing");
    for written in ["{}", r#"{"exception_routes":null}"#] {
        fs::write(folder.join(STATE_FILE), written).unwrap();
        let (state, unreadable) = read_state(&folder);
        assert!(state.exception_routes.is_none());
        assert_eq!(unreadable, [""; 0]);
    }
}

#[test]
fn a_state_file_that_cannot_be_read_holds_no_records() {
    let folder = TestFolder::new("file-unreadable");
    for written in ["", "not json", "[]", r#"{"exception_routes":{}"#] {
        fs::write(folder.join(STATE_FILE), written).unwrap();
        let (state, unreadable) = read_state(&folder);
        assert!(state.exception_routes.is_none());
        assert_eq!(unreadable.len(), 1, "{written}");
    }

    fs::remove_file(folder.join(STATE_FILE)).unwrap();
    fs::create_dir(folder.join(STATE_FILE)).unwrap();
    let (state, unreadable) = read_state(&folder);
    assert!(state.exception_routes.is_none());
    assert_eq!(unreadable.len(), 1);
}

#[test]
fn saving_over_a_state_file_that_cannot_be_read_keeps_the_new_record() {
    let folder = TestFolder::new("over-unreadable");
    fs::write(folder.join(STATE_FILE), "not json").unwrap();
    let (earlier, _reported) = manager(&folder);
    earlier.save(exception_routes(&["10.30.170.0/24"]));
    assert_eq!(
        reported_later(&folder),
        [r#"exception routes ["10.30.170.0/24"]"#]
    );
}

#[test]
fn a_draft_left_behind_is_replaced() {
    let folder = TestFolder::new("draft");
    fs::write(folder.join(STATE_DRAFT), r#"{"exception_routes":{"rou"#).unwrap();
    assert_eq!(reported_later(&folder), [""; 0]);

    let (earlier, _reported) = manager(&folder);
    earlier.save(exception_routes(&["10.30.170.0/24"]));
    assert!(!folder.join(STATE_DRAFT).exists());
    assert_eq!(
        reported_later(&folder),
        [r#"exception routes ["10.30.170.0/24"]"#]
    );
}

#[test]
fn the_state_file_is_not_written_where_there_is_no_folder() {
    let folder = TestFolder::new("no-folder");
    let file = folder.join("file");
    fs::write(&file, b"").unwrap();
    let state = State {
        exception_routes: Some(ExceptionRoutesRecord::default()),
    };

    assert!(write_state(&file, &state).is_err());
    assert!(write_state(&folder.join("missing"), &state).is_err());
}

#[test]
fn the_folder_of_the_state_file_is_made_before_the_manager_runs() {
    let folder = TestFolder::new("init");
    let records = folder.join("records");
    let (earlier, _reported) = manager(&records);
    earlier.init();
    earlier.save(exception_routes(&["10.30.170.0/24"]));
    earlier.init();
    assert_eq!(
        reported_later(&records),
        [r#"exception routes ["10.30.170.0/24"]"#]
    );
}

#[test]
fn work_is_done_in_the_order_it_was_put_in_until_the_manager_is_told_to_stop() {
    let folder = TestFolder::new("run");
    let (earlier, _reported) = manager(&folder);
    earlier.push(OperationStateWork::Save(exception_routes(&[
        "10.30.170.0/24",
    ])));
    earlier.push(OperationStateWork::Save(exception_routes(&[
        "10.30.161.16/32",
    ])));
    earlier.push(OperationStateWork::Stop);
    earlier.push(OperationStateWork::Save(exception_routes(&[
        "10.30.180.0/24",
    ])));
    earlier.run();

    assert_eq!(
        reported_later(&folder),
        [r#"exception routes ["10.30.161.16/32"]"#]
    );
}
