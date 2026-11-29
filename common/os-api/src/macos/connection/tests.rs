use std::io::ErrorKind;

use super::*;

// SAFETY: the declarations are those of <xpc/xpc.h>, with every XPC object as an untyped pointer.
unsafe extern "C" {
    fn xpc_connection_create(name: *const c_char, queue: *mut c_void) -> Object;
    fn xpc_connection_create_from_endpoint(endpoint: Object) -> Object;
    fn xpc_endpoint_create(connection: Object) -> Object;
}

// SAFETY: the declaration is that of <unistd.h>.
unsafe extern "C" {
    fn geteuid() -> u32;
}

const MAX: usize = 1024;

/// A connection point without a name and a connection to it, as the system makes them for a
/// registered name.
fn pair(listener_max: usize) -> (Listener, Connection) {
    // SAFETY: the connections are made here, not resumed, and handed to `Listener` and
    // `Connection`, which give their references up; the endpoint is given up here.
    unsafe {
        let listener = xpc_connection_create(ptr::null(), ptr::null_mut());
        let endpoint = xpc_endpoint_create(listener);
        let app = Connection::start(xpc_connection_create_from_endpoint(endpoint), MAX);
        xpc_release(endpoint);
        (Listener::start(listener, listener_max), app)
    }
}

/// Another connection to the connection point of `listener`.
fn another(listener: &Listener) -> Connection {
    // SAFETY: the listener holds its connection, the new connection passes to `Connection`, and
    // the endpoint is given up here.
    unsafe {
        let endpoint = xpc_endpoint_create(listener.xpc);
        let app = Connection::start(xpc_connection_create_from_endpoint(endpoint), MAX);
        xpc_release(endpoint);
        app
    }
}

#[test]
fn a_message_and_its_answer_arrive_as_they_were_sent() {
    let (listener, app) = pair(MAX);
    app.send(b"\x00request\xff").unwrap();
    let helper = listener.accept().unwrap();
    assert_eq!(helper.receive().unwrap().unwrap(), b"\x00request\xff");
    helper.send(b"answer").unwrap();
    assert_eq!(app.receive().unwrap().unwrap(), b"answer");
}

#[test]
fn messages_arrive_in_the_order_they_were_sent() {
    let (listener, app) = pair(MAX);
    for message in [&b"1"[..], b"2", b"3"] {
        app.send(message).unwrap();
    }
    let helper = listener.accept().unwrap();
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
fn the_helper_is_told_the_user_the_app_runs_as() {
    let (listener, app) = pair(MAX);
    app.send(b"1").unwrap();
    let helper = listener.accept().unwrap();
    // SAFETY: the call takes nothing and only reads.
    assert_eq!(helper.peer_user().unwrap(), unsafe { geteuid() });
}

#[test]
fn the_helper_sees_the_end_when_the_app_closes() {
    let (listener, app) = pair(MAX);
    app.send(b"first").unwrap();
    let helper = listener.accept().unwrap();
    assert_eq!(helper.receive().unwrap().unwrap(), b"first");
    drop(app);
    assert_eq!(helper.receive().unwrap(), None);
    assert_eq!(
        helper.send(b"late").unwrap_err().kind(),
        ErrorKind::BrokenPipe
    );
}

#[test]
fn the_app_sees_the_end_when_the_helper_closes() {
    let (listener, app) = pair(MAX);
    app.send(b"first").unwrap();
    let helper = listener.accept().unwrap();
    assert_eq!(helper.receive().unwrap().unwrap(), b"first");
    drop(helper);
    assert_eq!(app.receive().unwrap(), None);
    assert_eq!(app.send(b"late").unwrap_err().kind(), ErrorKind::BrokenPipe);
}

#[test]
fn after_the_end_every_receive_says_the_end() {
    let (listener, app) = pair(MAX);
    app.send(b"first").unwrap();
    let helper = listener.accept().unwrap();
    assert_eq!(helper.receive().unwrap().unwrap(), b"first");
    drop(helper);
    assert_eq!(app.receive().unwrap(), None);
    assert_eq!(app.receive().unwrap(), None);
}

#[test]
fn what_was_sent_arrives_before_the_end_when_the_sender_closes() {
    let (listener, app) = pair(MAX);
    for message in 0..100_u32 {
        app.send(&message.to_be_bytes()).unwrap();
    }
    drop(app);
    let helper = listener.accept().unwrap();
    for message in 0..100_u32 {
        assert_eq!(helper.receive().unwrap().unwrap(), message.to_be_bytes());
    }
    assert_eq!(helper.receive().unwrap(), None);
}

#[test]
fn every_connection_that_waits_is_accepted() {
    let (listener, first) = pair(MAX);
    let mut apps = vec![first];
    apps.extend((1..20).map(|_| another(&listener)));
    for (app, message) in apps.iter().zip(0_u32..) {
        app.send(&message.to_be_bytes()).unwrap();
    }
    let mut seen: Vec<_> = (0..20)
        .map(|_| listener.accept().unwrap().receive().unwrap().unwrap())
        .collect();
    seen.sort();
    assert_eq!(seen, (0..20_u32).map(u32::to_be_bytes).collect::<Vec<_>>());
}

#[test]
fn a_message_longer_than_the_connection_takes_is_refused() {
    let (listener, app) = pair(4);
    app.send(b"1234").unwrap();
    app.send(b"12345").unwrap();
    let helper = listener.accept().unwrap();
    assert_eq!(helper.receive().unwrap().unwrap(), b"1234");
    assert_eq!(helper.receive().unwrap_err().kind(), ErrorKind::InvalidData);
}

#[test]
fn what_is_not_a_message_is_refused() {
    let (listener, app) = pair(MAX);
    // SAFETY: the dictionary is made here and given up here, and `app` holds its connection.
    unsafe {
        let other = xpc_dictionary_create(ptr::null(), ptr::null(), 0);
        xpc_connection_send_message(app.xpc, other);
        xpc_release(other);
    }
    let helper = listener.accept().unwrap();
    assert_eq!(helper.receive().unwrap_err().kind(), ErrorKind::InvalidData);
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
fn a_connection_to_a_name_that_is_not_registered_ends() {
    let app = Connection::connect("com.qoor.FortiVPNManager.test.not-registered", MAX).unwrap();
    assert_eq!(app.receive().unwrap(), None);
    assert_eq!(app.send(b"late").unwrap_err().kind(), ErrorKind::BrokenPipe);
}

#[test]
fn a_connection_point_whose_name_is_not_registered_takes_no_connections() {
    let listener = Listener::open("com.qoor.FortiVPNManager.test.not-registered", MAX).unwrap();
    assert_eq!(
        listener.accept().err().unwrap().kind(),
        ErrorKind::ConnectionAborted
    );
}
