use std::io::ErrorKind;

use fvm_common_os_api::process::process_id_to_session_id;

use super::super::listener::{Listener, accept, connect_for_tests, open, open_for_tests};
use super::*;

/// The longest frame the tests' connections carry: a message of 1 MiB with its length.
const FRAME: usize = (1 << 20) + 4;

/// Writes `bytes` and waits until the writing is done.
fn write(connection: &mut Connection, bytes: &[u8]) {
    start_write(connection, bytes).unwrap();
    assert!(matches!(
        wait(connection),
        TransportEvent::WriteDone(Ok(()))
    ));
}

/// Reads what arrives next.
fn read(connection: &mut Connection) -> io::Result<Vec<u8>> {
    start_read(connection)?;
    match wait(connection) {
        TransportEvent::ReadDone(read) => read,
        _ => panic!("only a reading is in progress"),
    }
}

/// Reads until `length` bytes have arrived.
fn read_all(connection: &mut Connection, length: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    while bytes.len() < length {
        bytes.extend(read(connection).unwrap());
    }
    bytes
}

/// The Helper's connection and an app's connection to it, with the connection point.
fn pair() -> (Listener, Connection, Connection) {
    let listener = open_for_tests(FRAME).unwrap();
    let app = connect_for_tests(&listener).unwrap();
    let helper = accept(&listener).unwrap();
    (listener, helper, app)
}

/// Whether the writing in progress is done, without waiting for it.
fn written(connection: &mut Connection) -> bool {
    wake(&waker(connection));
    match wait(connection) {
        TransportEvent::WriteDone(done) => {
            done.unwrap();
            true
        }
        TransportEvent::Wakeup => false,
        TransportEvent::ReadDone(_) => panic!("no reading is in progress"),
    }
}

#[test]
fn what_is_written_arrives_as_it_was_written_both_ways() {
    let (_listener, mut helper, mut app) = pair();
    write(&mut app, b"\x00request\xff");
    assert_eq!(read(&mut helper).unwrap(), b"\x00request\xff");
    write(&mut helper, b"answer");
    assert_eq!(read(&mut app).unwrap(), b"answer");
}

#[test]
fn the_helper_is_told_the_session_the_app_runs_in() {
    let (_listener, helper, _app) = pair();
    assert_eq!(
        peer(&helper).unwrap(),
        process_id_to_session_id(std::process::id()).unwrap()
    );
}

#[test]
fn a_writing_the_pipe_holds_is_done_while_the_other_end_does_not_read() {
    let (_listener, mut helper, mut app) = pair();
    let longest = vec![7; FRAME];
    start_write(&mut app, &longest).unwrap();
    assert!(written(&mut app));
    assert_eq!(read_all(&mut helper, FRAME), longest);
}

#[test]
fn a_writing_the_pipe_cannot_hold_is_done_once_the_other_end_reads_it() {
    let (_listener, mut helper, mut app) = pair();
    let more = vec![7; 2 * FRAME];
    start_write(&mut app, &more).unwrap();
    assert!(!written(&mut app));
    assert_eq!(read_all(&mut helper, more.len()), more);
    assert!(matches!(wait(&mut app), TransportEvent::WriteDone(Ok(()))));
}

#[test]
fn a_writing_in_progress_fails_when_the_other_end_closes() {
    let (_listener, helper, mut app) = pair();
    start_write(&mut app, &vec![7; 2 * FRAME]).unwrap();
    assert!(!written(&mut app));
    drop(helper);
    assert!(matches!(wait(&mut app), TransportEvent::WriteDone(Err(_))));
}

#[test]
fn a_reading_fails_when_the_other_end_closes() {
    let (_listener, mut helper, app) = pair();
    drop(app);
    assert!(read(&mut helper).is_err());
}

#[test]
fn a_product_connection_point_lets_an_account_connect_but_only_the_system_take_connections() {
    let name = format!("fvm-io-test-{}-product", std::process::id());
    let listener = open(&name, FRAME).unwrap();
    let _app = connect(&name, FRAME).unwrap();
    let error = accept(&listener).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
}

#[test]
fn a_connection_point_of_a_name_that_is_taken_cannot_be_opened() {
    let first = open_for_tests(FRAME).unwrap();
    let error = open(&first.name, FRAME).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
}

#[test]
fn a_connection_point_that_is_not_there_cannot_be_connected_to() {
    let name = format!("fvm-io-test-{}-absent", std::process::id());
    let error = connect(&name, FRAME).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::NotFound);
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
