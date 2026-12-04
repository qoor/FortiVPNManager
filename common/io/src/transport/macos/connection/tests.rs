use std::io::ErrorKind;

use fvm_common_os_api::xpc::XpcEndpoint;

use super::super::listener::{Listener, accept, connect_for_tests, open, open_for_tests};
use super::*;

const NOT_REGISTERED: &str = "com.qoor.FortiVPNManager.test.not-registered";
/// The longest frame the tests' connections carry.
const FRAME: usize = 1024;

/// Writes `bytes` and waits until the writing is done.
fn write(connection: &mut Connection, bytes: &[u8]) {
    start_write(connection, bytes);
    assert!(matches!(
        wait(connection),
        TransportEvent::WriteDone(Ok(()))
    ));
}

/// Reads what arrives next.
fn read(connection: &mut Connection) -> io::Result<Vec<u8>> {
    start_read(connection);
    match wait(connection) {
        TransportEvent::ReadDone(read) => read,
        _ => panic!("only a reading is in progress"),
    }
}

/// An app's connection that wrote `first`, and the Helper's connection that took it, with the
/// connection point that keeps them.
fn pair(first: &[u8]) -> (Listener, Connection, Connection) {
    let listener = open_for_tests(FRAME);
    let mut app = connect_for_tests(&listener);
    write(&mut app, first);
    let helper = accept(&listener).unwrap();
    (listener, helper, app)
}

#[test]
fn what_is_written_arrives_as_it_was_written_both_ways() {
    let (_listener, mut helper, mut app) = pair(b"\x00request\xff");
    assert_eq!(read(&mut helper).unwrap(), b"\x00request\xff");
    write(&mut helper, b"answer");
    assert_eq!(read(&mut app).unwrap(), b"answer");
}

#[test]
fn writings_arrive_in_the_order_they_were_written() {
    let (_listener, mut helper, mut app) = pair(b"1");
    write(&mut app, b"2");
    write(&mut app, b"3");
    for expected in [&b"1"[..], b"2", b"3"] {
        assert_eq!(read(&mut helper).unwrap(), expected);
    }
}

#[test]
fn a_writing_is_not_done_while_the_other_end_has_not_taken_more_than_it_may() {
    let listener = open_for_tests(FRAME);
    let created = XpcConnection::create_from_endpoint(&XpcEndpoint::create(&listener.point));
    let (release, released) = mpsc::channel::<()>();
    let released = Mutex::new(released);
    let app = created.activate(move |_| {
        let _ = released.lock().unwrap().recv();
    });
    let mut first = XpcDictionary::create();
    first.set_data(MESSAGE, b"first");
    app.send_message(&first);
    let mut helper = accept(&listener).unwrap();
    let waker = waker(&helper);
    let mut written = 0;
    loop {
        start_write(&mut helper, &[written]);
        wake(&waker);
        match wait(&mut helper) {
            TransportEvent::WriteDone(done) => {
                done.unwrap();
                written += 1;
            }
            TransportEvent::Wakeup => break,
            TransportEvent::ReadDone(_) => panic!("no reading is in progress"),
        }
    }
    assert!(usize::from(written) >= SEND_WINDOW, "{written}");
    drop(release);
    assert!(matches!(
        wait(&mut helper),
        TransportEvent::WriteDone(Ok(()))
    ));
}

#[test]
fn a_message_longer_than_the_connection_takes_is_not_taken() {
    let listener = open_for_tests(FRAME);
    let mut app = connect_for_tests(&listener);
    write(&mut app, &[7; FRAME]);
    write(&mut app, &[7; FRAME + 1]);
    let mut helper = accept(&listener).unwrap();
    assert_eq!(read(&mut helper).unwrap().len(), FRAME);
    assert_eq!(
        read(&mut helper).unwrap_err().kind(),
        ErrorKind::InvalidData
    );
}

#[test]
fn the_helper_is_told_the_user_the_app_runs_as() {
    let (_listener, helper, _app) = pair(b"1");
    assert_eq!(peer(&helper), nix::unistd::geteuid().as_raw());
}

#[test]
fn what_was_written_arrives_before_the_end_when_the_writer_is_dropped() {
    let (_listener, mut helper, mut app) = pair(b"first");
    write(&mut app, b"last");
    drop(app);
    assert_eq!(read(&mut helper).unwrap(), b"first");
    assert_eq!(read(&mut helper).unwrap(), b"last");
    assert_eq!(read(&mut helper).unwrap_err().kind(), ErrorKind::BrokenPipe);
}

#[test]
fn a_writing_after_the_end_is_not_done() {
    let (_listener, mut helper, app) = pair(b"first");
    drop(app);
    assert_eq!(read(&mut helper).unwrap(), b"first");
    assert_eq!(read(&mut helper).unwrap_err().kind(), ErrorKind::BrokenPipe);
    start_write(&mut helper, b"late");
    assert!(matches!(
        wait(&mut helper),
        TransportEvent::WriteDone(Err(_))
    ));
}

#[test]
fn every_connection_that_waits_is_accepted() {
    let listener = open_for_tests(FRAME);
    let mut apps: Vec<_> = (0..20_u8).map(|_| connect_for_tests(&listener)).collect();
    for (app, index) in apps.iter_mut().zip(0_u8..) {
        write(app, &[index]);
    }
    let mut seen: Vec<_> = (0..20)
        .map(|_| read(&mut accept(&listener).unwrap()).unwrap())
        .collect();
    seen.sort();
    assert_eq!(
        seen,
        (0..20_u8).map(|index| vec![index]).collect::<Vec<_>>()
    );
}

#[test]
#[should_panic(expected = "the name holds no NUL")]
fn a_connection_to_a_name_that_holds_a_nul_is_not_made() {
    let _ = connect("na\0me", FRAME);
}

#[test]
#[should_panic(expected = "the name holds no NUL")]
fn a_connection_point_of_a_name_that_holds_a_nul_is_not_opened() {
    let _ = open("na\0me", FRAME);
}

#[test]
fn a_connection_to_a_name_that_is_not_registered_ends() {
    let mut app = connect(NOT_REGISTERED, FRAME);
    assert_eq!(read(&mut app).unwrap_err().kind(), ErrorKind::BrokenPipe);
}

#[test]
fn a_connection_point_whose_name_is_not_registered_takes_no_connections() {
    let listener = open(NOT_REGISTERED, FRAME);
    assert_eq!(
        accept(&listener).err().unwrap().kind(),
        ErrorKind::ConnectionAborted
    );
}
