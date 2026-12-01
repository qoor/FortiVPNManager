use super::*;

#[test]
fn only_the_gateways_login_form_asks_for_the_password() {
    assert_eq!(form_credential(Some("_login")), Credential::Password);
    for auth_id in ["_challenge", "_LOGIN", "loginForm", ""] {
        assert_eq!(form_credential(Some(auth_id)), Credential::Otp, "{auth_id}");
    }
}

#[test]
fn the_username_goes_into_a_text_field_named_for_it() {
    for name in ["username", "USER", "uname", "Username_2"] {
        assert_eq!(
            field_value(FieldKind::Text, Some(name), false),
            FieldValue::Username,
            "{name}"
        );
    }
    for name in [Some("use"), Some("domain"), Some(""), Some("us€r"), None] {
        assert_eq!(
            field_value(FieldKind::Text, name, false),
            FieldValue::Unchanged,
            "{name:?}"
        );
    }
}

#[test]
fn the_secret_goes_into_a_password_field() {
    for name in [Some("credential"), Some("code"), None] {
        assert_eq!(
            field_value(FieldKind::Password, name, false),
            FieldValue::Secret,
            "{name:?}"
        );
    }
}

#[test]
fn other_fields_and_fields_openconnect_fills_in_are_left_alone() {
    assert_eq!(
        field_value(FieldKind::Other, Some("username"), false),
        FieldValue::Unchanged
    );
    for kind in [FieldKind::Text, FieldKind::Password] {
        assert_eq!(
            field_value(kind, Some("username"), true),
            FieldValue::Unchanged
        );
    }
}
