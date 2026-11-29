use super::*;
use crate::protocol::encoding::{decode, encode};

#[test]
fn the_request_of_version_1_has_its_fixed_form() {
    let form = br#"{"min":1,"max":3}"#;
    assert_eq!(encode(&NegotiationRequest { min: 1, max: 3 }), form);
    let read: NegotiationRequest = decode(form).unwrap();
    assert_eq!((read.min, read.max), (1, 3));
}

#[test]
fn the_response_of_version_1_has_its_fixed_form() {
    let form = br#"{"version":2,"helper_version":"1.4.0"}"#;
    let response = NegotiationResponse {
        version: 2,
        helper_version: "1.4.0".to_owned(),
    };
    assert_eq!(encode(&response), form);
    let read: NegotiationResponse = decode(form).unwrap();
    assert_eq!((read.version, read.helper_version.as_str()), (2, "1.4.0"));
}

#[test]
fn a_request_includes_the_versions_from_its_min_to_its_max() {
    let request = NegotiationRequest { min: 2, max: 4 };
    assert!(!request.includes(1));
    assert!(request.includes(2));
    assert!(request.includes(3));
    assert!(request.includes(4));
    assert!(!request.includes(5));
}

#[test]
fn a_request_whose_min_is_above_its_max_includes_no_version() {
    let request = NegotiationRequest { min: 3, max: 2 };
    assert!(!request.includes(2));
    assert!(!request.includes(3));
}

#[test]
fn a_message_from_a_later_version_is_read_by_the_fields_of_version_1() {
    let read: NegotiationRequest = decode(br#"{"min":2,"max":5,"later":"field"}"#).unwrap();
    assert_eq!((read.min, read.max), (2, 5));
    let read: NegotiationResponse =
        decode(br#"{"version":2,"helper_version":"1.4.0","later":"field"}"#).unwrap();
    assert_eq!((read.version, read.helper_version.as_str()), (2, "1.4.0"));
}

#[test]
fn bytes_that_are_not_the_message_asked_for_are_refused() {
    for bytes in [
        &b""[..],
        b"not json",
        br#"{"min":1}"#,
        br#"{"min":"1","max":1}"#,
        br#"{"min":-1,"max":1}"#,
        br#"{"min":1,"max":4294967296}"#,
        b"1",
    ] {
        assert!(decode::<NegotiationRequest>(bytes).is_err());
    }
    assert!(decode::<NegotiationResponse>(br#"{"version":1,"helper_version":1}"#).is_err());
}

#[test]
fn a_message_whose_values_have_no_names_is_refused() {
    assert!(decode::<NegotiationRequest>(b"[1,3]").is_err());
    assert!(decode::<NegotiationResponse>(br#"[2,"1.4.0"]"#).is_err());
}
