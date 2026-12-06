use fvm_common_base::protocol::ChannelMessage;
use fvm_common_base::protocol::encoding::encode;

use super::*;

fn arrived(message: &[u8]) -> ChannelEvent {
    ChannelEvent::MessageArrived(ChannelMessage(message.to_vec()))
}

fn answer(version: u32) -> ChannelEvent {
    arrived(&encode(&NegotiationResponse {
        version,
        helper_version: "26.4.0".to_owned(),
    }))
}

#[test]
fn an_answer_with_a_version_the_app_speaks_is_a_negotiation_that_succeeded() {
    assert_eq!(negotiation(&answer(PROTOCOL_VERSION)), Ok(()));
    assert_eq!(
        negotiation(&arrived(
            br#"{"version":1,"helper_version":"26.4.0","later":true}"#
        )),
        Ok(())
    );
}

#[test]
fn an_answer_with_a_version_the_app_does_not_speak_fails_with_that_version() {
    for version in [0, PROTOCOL_VERSION + 1] {
        assert_eq!(
            negotiation(&answer(version)),
            Err(NegotiationFailure::Version(version))
        );
    }
}

#[test]
fn an_answer_that_cannot_be_read_fails() {
    for message in [
        &br#"{"version":1}"#[..],
        br#"{"version":"1","helper_version":"26.4.0"}"#,
        br#"[1,"26.4.0"]"#,
        b"not json",
        b"",
    ] {
        assert_eq!(
            negotiation(&arrived(message)),
            Err(NegotiationFailure::Unreadable)
        );
    }
}

#[test]
fn a_connection_that_closed_before_an_answer_fails() {
    assert_eq!(
        negotiation(&ChannelEvent::Disconnected),
        Err(NegotiationFailure::Closed)
    );
}

#[test]
fn the_closing_after_the_helper_told_it_was_stopping_is_the_helpers_stop() {
    assert_eq!(closing(true), Closing::HelperStopped);
    assert_eq!(closing(false), Closing::Lost);
}
