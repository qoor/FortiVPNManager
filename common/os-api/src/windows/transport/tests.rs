use std::io::ErrorKind;

use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;

use super::*;

/// The longest frame the tests' connections carry: a message of 1 MiB with its length.
const FRAME: usize = (1 << 20) + 4;

/// Writes `bytes` and waits until the writing is done.
fn write(transport: &mut Transport, bytes: &[u8]) {
    transport.start_write(bytes).unwrap();
    assert!(matches!(
        transport.wait(),
        TransportEvent::WriteDone(Ok(()))
    ));
}

/// Reads what arrives next.
fn read(transport: &mut Transport) -> io::Result<Vec<u8>> {
    transport.start_read()?;
    match transport.wait() {
        TransportEvent::ReadDone(read) => read,
        _ => panic!("only a reading is in progress"),
    }
}

/// Reads until `length` bytes have arrived.
fn read_all(transport: &mut Transport, length: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    while bytes.len() < length {
        bytes.extend(read(transport).unwrap());
    }
    bytes
}

/// The Helper's transport and an app's transport connected to it, with the connection point.
fn pair() -> (Listener, Transport, Transport) {
    let listener = Listener::for_tests(FRAME).unwrap();
    let app = listener.connect_for_tests().unwrap();
    let helper = listener.accept().unwrap();
    (listener, helper, app)
}

/// Whether the writing in progress is done, without waiting for it.
fn written(transport: &mut Transport) -> bool {
    transport.waker().wake();
    match transport.wait() {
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
    let mut session = 0;
    // SAFETY: `session` is a place to write to.
    assert_ne!(
        unsafe { ProcessIdToSessionId(std::process::id(), &raw mut session) },
        0
    );
    assert_eq!(helper.peer_user().unwrap(), session);
}

#[test]
fn a_writing_the_pipe_holds_is_done_while_the_other_end_does_not_read() {
    let (_listener, mut helper, mut app) = pair();
    let longest = vec![7; FRAME];
    app.start_write(&longest).unwrap();
    assert!(written(&mut app));
    assert_eq!(read_all(&mut helper, FRAME), longest);
}

#[test]
fn a_writing_the_pipe_cannot_hold_is_done_once_the_other_end_reads_it() {
    let (_listener, mut helper, mut app) = pair();
    let more = vec![7; 2 * FRAME];
    app.start_write(&more).unwrap();
    assert!(!written(&mut app));
    assert_eq!(read_all(&mut helper, more.len()), more);
    assert!(matches!(app.wait(), TransportEvent::WriteDone(Ok(()))));
}

#[test]
fn a_writing_in_progress_fails_when_the_other_end_closes() {
    let (_listener, helper, mut app) = pair();
    app.start_write(&vec![7; 2 * FRAME]).unwrap();
    assert!(!written(&mut app));
    drop(helper);
    assert!(matches!(app.wait(), TransportEvent::WriteDone(Err(_))));
}

#[test]
fn a_reading_fails_when_the_other_end_closes() {
    let (_listener, mut helper, app) = pair();
    drop(app);
    assert!(read(&mut helper).is_err());
}

#[test]
fn a_product_connection_point_lets_an_account_connect_but_only_the_system_take_connections() {
    let name = format!("fvm-os-api-test-{}-product", std::process::id());
    let listener = Listener::open(&name, FRAME).unwrap();
    let _app = Transport::connect(&name, FRAME).unwrap();
    let error = listener.accept().err().unwrap();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
}

#[test]
fn a_connection_point_of_a_name_that_is_taken_cannot_be_opened() {
    let first = Listener::for_tests(FRAME).unwrap();
    let error = Listener::open(&first.name, FRAME).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
}

#[test]
fn a_connection_point_that_is_not_there_cannot_be_connected_to() {
    let name = format!("fvm-os-api-test-{}-absent", std::process::id());
    let error = Transport::connect(&name, FRAME).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::NotFound);
}

#[test]
#[should_panic(expected = "the name holds no NUL")]
fn a_connection_to_a_name_that_holds_a_nul_is_not_made() {
    let _ = Transport::connect("na\0me", FRAME);
}

#[test]
#[should_panic(expected = "the name holds no NUL")]
fn a_connection_point_of_a_name_that_holds_a_nul_is_not_opened() {
    let _ = Listener::open("na\0me", FRAME);
}
