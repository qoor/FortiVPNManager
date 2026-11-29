use super::*;

#[test]
fn the_request_of_version_1_has_its_fixed_form() {
    let request = NegotiationRequest { min: 1, max: 3 };
    assert_eq!(encode(&request), br#"{"min":1,"max":3}"#);
    assert_eq!(decode(br#"{"min":1,"max":3}"#), Ok(request));
}

#[test]
fn the_response_of_version_1_has_its_fixed_form() {
    let response = NegotiationResponse {
        version: 2,
        helper_version: "1.4.0".to_owned(),
    };
    assert_eq!(
        encode(&response),
        br#"{"version":2,"helper_version":"1.4.0"}"#
    );
    assert_eq!(
        decode(br#"{"version":2,"helper_version":"1.4.0"}"#),
        Ok(response)
    );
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
    assert_eq!(
        decode(br#"{"min":2,"max":5,"later":"field"}"#),
        Ok(NegotiationRequest { min: 2, max: 5 })
    );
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
        assert_eq!(decode::<NegotiationRequest>(bytes), Err(DecodeError));
    }
    assert_eq!(
        decode::<NegotiationResponse>(br#"{"version":1,"helper_version":1}"#),
        Err(DecodeError)
    );
}

#[test]
fn the_error_does_not_show_what_the_message_held() {
    let error = decode::<NegotiationRequest>(br#"{"min":"a secret","max":1}"#).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the message does not have the expected form"
    );
    assert_eq!(format!("{error:?}"), "DecodeError");
}
