use super::*;

#[test]
fn a_frame_is_the_length_in_four_bytes_then_the_message() {
    assert_eq!(frame(b"abc"), b"\x00\x00\x00\x03abc");
    assert_eq!(frame(b""), b"\x00\x00\x00\x00");
}

#[test]
fn messages_come_out_of_frames_whatever_pieces_their_bytes_arrive_in() {
    let mut bytes = frame(b"first");
    bytes.extend(frame(b""));
    bytes.extend(frame(b"third"));
    for piece in [1, 2, 3, 5, 7, bytes.len()] {
        let mut parser = FrameParser::default();
        let mut messages = Vec::new();
        for chunk in bytes.chunks(piece) {
            parser.push(chunk);
            while let Some(message) = parser.next_message(16).unwrap() {
                messages.push(message);
            }
        }
        assert_eq!(
            messages,
            [&b"first"[..], b"", b"third"],
            "pieces of {piece}"
        );
    }
}

#[test]
fn a_frame_not_whole_yet_gives_no_message() {
    let mut parser = FrameParser::default();
    parser.push(&frame(b"message")[..6]);
    assert_eq!(parser.next_message(16), Ok(None));
    parser.push(b"\x00\x00");
    assert_eq!(parser.next_message(16), Ok(None));
}

#[test]
fn a_frame_longer_than_the_connection_takes_is_refused() {
    let mut parser = FrameParser::default();
    parser.push(&frame(b"1234"));
    parser.push(&frame(b"12345"));
    assert_eq!(parser.next_message(4), Ok(Some(b"1234".to_vec())));
    assert_eq!(parser.next_message(4), Err(FrameTooLong));
}
