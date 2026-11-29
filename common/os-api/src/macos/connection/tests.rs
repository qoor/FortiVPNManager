use std::io::ErrorKind;

use super::*;

// SAFETY: the declarations are those of <xpc/xpc.h>, with every XPC object as an untyped pointer.
unsafe extern "C" {
    fn xpc_connection_create(name: *const c_char, queue: *mut c_void) -> Object;
    fn xpc_connection_create_from_endpoint(endpoint: Object) -> Object;
    fn xpc_endpoint_create(connection: Object) -> Object;
}

const MAX: usize = 1024;

/// A connection point without a name and a connection to it, as the system makes them for a
/// registered name.
fn pair(listener_max: usize) -> (Listener, Connection) {
    // SAFETY: the connections are made here and handed to `Listener` and `Connection`, which give
    // their references up; the endpoint is given up here.
    unsafe {
        let listener = xpc_connection_create(ptr::null(), ptr::null_mut());
        let endpoint = xpc_endpoint_create(listener);
        let app = Connection::start(xpc_connection_create_from_endpoint(endpoint), MAX);
        xpc_release(endpoint);
        (Listener::start(listener, listener_max), app)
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

#[test]
fn a_name_with_a_nul_is_refused() {
    assert_eq!(
        Connection::connect("a\0b", MAX).err().unwrap().kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(
        Listener::open("a\0b", MAX).err().unwrap().kind(),
        ErrorKind::InvalidInput
    );
}
