use std::io::ErrorKind;

use super::super::xpc::XpcConnection;
use super::*;

// SAFETY: the declaration is that of <unistd.h>.
unsafe extern "C" {
    fn geteuid() -> u32;
}

const NOT_REGISTERED: &str = "com.qoor.FortiVPNManager.test.not-registered";
/// The longest frame the tests' connections carry.
const FRAME: usize = 1024;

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
    transport.start_read().unwrap();
    match transport.wait() {
        TransportEvent::ReadDone(read) => read,
        _ => panic!("only a reading is in progress"),
    }
}

/// An app's transport that wrote `first`, and the Helper's transport that took it, with the
/// connection point that keeps them.
fn pair(first: &[u8]) -> (Listener, Transport, Transport) {
    let listener = Listener::for_tests(FRAME).unwrap();
    let mut app = listener.connect_for_tests().unwrap();
    write(&mut app, first);
    let helper = listener.accept().unwrap();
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
    let listener = Listener::for_tests(FRAME).unwrap();
    let app = XpcConnection::to_point(&listener.point);
    let (release, released) = mpsc::channel::<()>();
    let released = Mutex::new(released);
    app.set_event_handler(move |_| {
        let _ = released.lock().unwrap().recv();
    });
    app.resume();
    app.send(b"first");
    let mut helper = listener.accept().unwrap();
    let waker = helper.waker();
    let mut written = 0;
    loop {
        helper.start_write(&[written]).unwrap();
        waker.wake();
        match helper.wait() {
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
    assert!(matches!(helper.wait(), TransportEvent::WriteDone(Ok(()))));
}

#[test]
fn a_message_longer_than_the_connection_takes_is_not_taken() {
    let listener = Listener::for_tests(FRAME).unwrap();
    let mut app = listener.connect_for_tests().unwrap();
    write(&mut app, &[7; FRAME]);
    write(&mut app, &[7; FRAME + 1]);
    let mut helper = listener.accept().unwrap();
    assert_eq!(read(&mut helper).unwrap().len(), FRAME);
    assert_eq!(
        read(&mut helper).unwrap_err().kind(),
        ErrorKind::InvalidData
    );
}

#[test]
fn the_helper_is_told_the_user_the_app_runs_as() {
    let (_listener, helper, _app) = pair(b"1");
    // SAFETY: the call takes nothing and only reads.
    assert_eq!(helper.peer_user().unwrap(), unsafe { geteuid() });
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
    helper.start_write(b"late").unwrap();
    assert!(matches!(helper.wait(), TransportEvent::WriteDone(Err(_))));
}

#[test]
fn every_connection_that_waits_is_accepted() {
    let listener = Listener::for_tests(FRAME).unwrap();
    let mut apps: Vec<_> = (0..20_u8)
        .map(|_| listener.connect_for_tests().unwrap())
        .collect();
    for (app, index) in apps.iter_mut().zip(0_u8..) {
        write(app, &[index]);
    }
    let mut seen: Vec<_> = (0..20)
        .map(|_| read(&mut listener.accept().unwrap()).unwrap())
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
    let _ = Transport::connect("na\0me", FRAME);
}

#[test]
#[should_panic(expected = "the name holds no NUL")]
fn a_connection_point_of_a_name_that_holds_a_nul_is_not_opened() {
    let _ = Listener::open("na\0me", FRAME);
}

#[test]
fn a_connection_to_a_name_that_is_not_registered_ends() {
    let mut app = Transport::connect(NOT_REGISTERED, FRAME).unwrap();
    assert_eq!(read(&mut app).unwrap_err().kind(), ErrorKind::BrokenPipe);
}

#[test]
fn a_connection_point_whose_name_is_not_registered_takes_no_connections() {
    let listener = Listener::open(NOT_REGISTERED, FRAME).unwrap();
    assert_eq!(
        listener.accept().err().unwrap().kind(),
        ErrorKind::ConnectionAborted
    );
}
