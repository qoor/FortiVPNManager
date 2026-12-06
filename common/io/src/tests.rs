use super::*;

const MAX: usize = 1024;
const LARGE: usize = 1 << 20;

/// The Helper's connection and an app's connection that sent `first`, with the connection point
/// that keeps them. The Helper's connection takes messages of `helper_max` bytes at most.
fn pair(
    first: &[u8],
    helper_max: usize,
) -> (<IoLoop as Transport>::Listener, Connection, Connection) {
    let listener = IoLoop::open_for_tests(LARGE + 4).unwrap();
    let app = Connection::start(IoLoop::connect_for_tests(&listener).unwrap(), false, LARGE);
    app.send(first).unwrap();
    let helper = Connection::start(IoLoop::accept(&listener).unwrap(), true, helper_max);
    (listener, helper, app)
}

#[test]
fn a_message_and_its_answer_arrive_as_they_were_sent() {
    let (_listener, helper, app) = pair(b"\x00request\xff", MAX);
    assert_eq!(helper.receive().unwrap().unwrap(), b"\x00request\xff");
    helper.send(b"answer").unwrap();
    assert_eq!(app.receive().unwrap().unwrap(), b"answer");
}

#[test]
fn messages_arrive_in_the_order_they_were_sent() {
    let (_listener, helper, app) = pair(b"1", MAX);
    app.send(b"2").unwrap();
    app.send(b"3").unwrap();
    for expected in [&b"1"[..], b"2", b"3"] {
        assert_eq!(helper.receive().unwrap().unwrap(), expected);
    }
}

#[test]
fn messages_sent_while_the_other_end_does_not_receive_all_arrive_later() {
    let (_listener, helper, app) = pair(b"first", MAX);
    let messages: Vec<Vec<u8>> = (0..5_u8).map(|index| vec![index; LARGE]).collect();
    for message in &messages {
        helper.send(message).unwrap();
    }
    drop(helper);
    for message in &messages {
        assert_eq!(app.receive().unwrap().as_ref(), Some(message));
    }
    assert_eq!(app.receive().unwrap(), None);
}

#[test]
fn what_was_sent_arrives_before_the_end_when_the_sender_is_dropped() {
    let (_listener, helper, app) = pair(b"first", MAX);
    app.send(b"last").unwrap();
    drop(app);
    assert_eq!(helper.receive().unwrap().unwrap(), b"first");
    assert_eq!(helper.receive().unwrap().unwrap(), b"last");
    assert_eq!(helper.receive().unwrap(), None);
    assert_eq!(helper.receive().unwrap(), None);
}

#[test]
fn a_closed_connection_ends_at_both_ends_after_what_was_sent() {
    let (_listener, helper, app) = pair(b"first", MAX);
    app.send(b"last").unwrap();
    app.close();
    assert_eq!(
        app.send(b"late").unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    assert_eq!(helper.receive().unwrap().unwrap(), b"first");
    assert_eq!(helper.receive().unwrap().unwrap(), b"last");
    assert_eq!(helper.receive().unwrap(), None);
    assert_eq!(app.receive().unwrap(), None);
}

#[test]
fn a_connection_whose_other_end_ended_takes_no_more_messages() {
    let (_listener, helper, app) = pair(b"first", MAX);
    drop(app);
    assert_eq!(helper.receive().unwrap().unwrap(), b"first");
    assert_eq!(helper.receive().unwrap(), None);
    assert_eq!(
        helper.send(b"late").unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
}

#[test]
fn a_message_longer_than_the_connection_takes_is_refused() {
    let (_listener, helper, app) = pair(b"1234", 4);
    app.send(b"12345").unwrap();
    assert_eq!(helper.receive().unwrap().unwrap(), b"1234");
    assert_eq!(
        helper.receive().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn a_connection_that_ends_inside_a_message_has_ended() {
    let listener = IoLoop::open_for_tests(LARGE + 4).unwrap();
    let mut app = IoLoop::connect_for_tests(&listener).unwrap();
    IoLoop::start_write(&mut app, b"\x00\x00\x00\x09cut").unwrap();
    assert!(matches!(
        IoLoop::wait(&mut app),
        TransportEvent::WriteDone(Ok(()))
    ));
    let helper = Connection::start(IoLoop::accept(&listener).unwrap(), true, MAX);
    drop(app);
    assert_eq!(helper.receive().unwrap(), None);
}
