use super::*;

#[test]
fn a_request_that_includes_the_helpers_version_is_answered_with_that_version() {
    for request in [
        &br#"{"min":1,"max":1}"#[..],
        br#"{"min":0,"max":7}"#,
        br#"{"min":1,"max":1,"later":true}"#,
    ] {
        let answer = negotiation_answer(request).unwrap();
        let answer: NegotiationResponse = decode(&answer).unwrap();
        assert_eq!(answer.version, PROTOCOL_VERSION);
        assert_eq!(answer.helper_version, VERSION);
    }
}

#[test]
fn a_first_message_that_is_no_such_request_gets_no_answer() {
    for first in [
        &br#"{"min":2,"max":3}"#[..],
        br#"{"min":0,"max":0}"#,
        br#"{"min":3,"max":1}"#,
        br#"{"min":1}"#,
        b"[1,1]",
        br#"{"channel":1,"sequence":1,"kind":1,"body":{}}"#,
        b"not json",
        b"",
    ] {
        assert!(negotiation_answer(first).is_none());
    }
}
