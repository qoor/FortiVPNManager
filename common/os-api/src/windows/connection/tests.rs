use std::fs::OpenOptions;
use std::io::ErrorKind;

use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;

use super::*;

/// As `ACCESS`, and the account the tests run as may also take more than one connection.
const TEST_ACCESS: &U16CStr = u16cstr!("D:P(A;;GA;;;SY)(A;;GA;;;OW)(A;;0x12019b;;;AU)");
const MAX: usize = 1024;

fn name_for(test: &str) -> String {
    format!("fvm-os-api-test-{}-{test}", std::process::id())
}

fn listen(test: &str, max_message_bytes: usize) -> Listener {
    Listener::open_for(&name_for(test), TEST_ACCESS, max_message_bytes).unwrap()
}

fn pair(test: &str, helper_max: usize) -> (Connection, Connection) {
    let listener = listen(test, helper_max);
    let app = Connection::connect(&name_for(test), MAX).unwrap();
    (listener.accept().unwrap(), app)
}

#[test]
fn a_message_and_its_answer_arrive_as_they_were_sent() {
    let (helper, app) = pair("answer", MAX);
    app.send(b"\x00request\xff").unwrap();
    assert_eq!(helper.receive().unwrap().unwrap(), b"\x00request\xff");
    helper.send(b"answer").unwrap();
    assert_eq!(app.receive().unwrap().unwrap(), b"answer");
}

#[test]
fn messages_arrive_in_the_order_they_were_sent() {
    let (helper, app) = pair("order", MAX);
    for message in [&b"1"[..], b"2", b"3"] {
        app.send(message).unwrap();
    }
    for message in [&b"1"[..], b"2", b"3"] {
        assert_eq!(helper.receive().unwrap().unwrap(), message);
    }
    for message in [&b"a"[..], b"b", b"c"] {
        helper.send(message).unwrap();
    }
    for message in [&b"a"[..], b"b", b"c"] {
        assert_eq!(app.receive().unwrap().unwrap(), message);
    }
}

#[test]
fn the_helper_can_send_before_the_app_does() {
    let (helper, app) = pair("first", MAX);
    helper.send(b"change").unwrap();
    assert_eq!(app.receive().unwrap().unwrap(), b"change");
}

#[test]
fn the_helper_is_told_the_session_the_app_runs_in() {
    let (helper, _app) = pair("user", MAX);
    let mut session = 0;
    // SAFETY: `session` is a place to write to.
    assert_ne!(
        unsafe { ProcessIdToSessionId(std::process::id(), &raw mut session) },
        0
    );
    assert_eq!(helper.peer_user().unwrap(), session);
}

#[test]
fn the_helper_sees_the_end_when_the_app_closes() {
    let (helper, app) = pair("app-closes", MAX);
    app.send(b"last").unwrap();
    drop(app);
    assert_eq!(helper.receive().unwrap().unwrap(), b"last");
    assert_eq!(helper.receive().unwrap(), None);
}

#[test]
fn the_app_sees_the_end_when_the_helper_closes() {
    let (helper, app) = pair("helper-closes", MAX);
    helper.send(b"last").unwrap();
    drop(helper);
    assert_eq!(app.receive().unwrap().unwrap(), b"last");
    assert_eq!(app.receive().unwrap(), None);
}

#[test]
fn after_the_end_every_receive_says_the_end() {
    let (helper, app) = pair("ended", MAX);
    drop(helper);
    assert_eq!(app.receive().unwrap(), None);
    assert_eq!(app.receive().unwrap(), None);
}

#[test]
fn a_product_connection_point_lets_an_account_connect_but_only_the_system_take_connections() {
    let listener = Listener::open(&name_for("product"), MAX).unwrap();
    let _app = Connection::connect(&name_for("product"), MAX).unwrap();
    let error = listener.accept().err().unwrap();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
}

#[test]
fn a_message_longer_than_the_connection_takes_is_refused() {
    let (helper, app) = pair("too-long", 4);
    app.send(b"1234").unwrap();
    app.send(b"12345").unwrap();
    assert_eq!(helper.receive().unwrap().unwrap(), b"1234");
    assert_eq!(helper.receive().unwrap_err().kind(), ErrorKind::InvalidData);
}

#[test]
fn a_connection_that_ends_inside_a_message_has_ended() {
    for (test, written) in [
        ("cut-length", &b"\x00\x00"[..]),
        ("cut-message", b"\x00\x00\x00\x09cut"),
    ] {
        let listener = listen(test, MAX);
        let mut app = OpenOptions::new()
            .write(true)
            .open(path_of(&name_for(test)))
            .unwrap();
        let helper = listener.accept().unwrap();
        app.write_all(written).unwrap();
        drop(app);
        assert_eq!(helper.receive().unwrap(), None);
    }
}

#[test]
#[should_panic(expected = "the name holds no NUL")]
fn a_connection_to_a_name_that_holds_a_nul_is_not_made() {
    let _ = Connection::connect("na\0me", MAX);
}

#[test]
#[should_panic(expected = "the name holds no NUL")]
fn a_connection_point_of_a_name_that_holds_a_nul_is_not_opened() {
    let _ = Listener::open("na\0me", MAX);
}

#[test]
fn a_connection_point_that_is_not_there_cannot_be_connected_to() {
    let error = Connection::connect(&name_for("absent"), MAX).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::NotFound);
}

#[test]
fn a_connection_point_of_a_name_that_is_taken_cannot_be_opened() {
    let _first = listen("taken", MAX);
    let error = Listener::open_for(&name_for("taken"), TEST_ACCESS, MAX)
        .err()
        .unwrap();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
}
