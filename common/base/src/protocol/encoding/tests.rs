use std::collections::BTreeMap;

use super::*;

#[test]
fn the_error_does_not_show_what_the_message_held() {
    let error = decode::<BTreeMap<String, u32>>(br#"{"value":"a secret"}"#).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the message does not have the expected form"
    );
    assert_eq!(format!("{error:?}"), "DecodeError");
}
