use super::*;

const CLIENT: Client = Client {
    id: "123-abc.apps.googleusercontent.com",
    secret: "s3cr&t+x",
};

fn secret(value: &str) -> Secret {
    Secret::new(value.to_owned())
}

fn is_base64url(text: &str) -> bool {
    text.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn form(pairs: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    pairs
        .iter()
        .map(|(name, value)| (*name, (*value).to_owned()))
        .collect()
}

#[test]
fn the_challenge_of_rfc_7636_appendix_b() {
    assert_eq!(
        challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

#[test]
fn a_new_pkce_holds_the_challenge_of_its_verifier() {
    let pkce = new_pkce();
    assert_eq!(pkce.verifier.len(), 43);
    assert!(is_base64url(&pkce.verifier));
    assert_eq!(pkce.challenge, challenge(&pkce.verifier));
    assert_ne!(new_pkce().verifier, pkce.verifier);
}

#[test]
fn a_new_state_is_random_base64url() {
    let state = new_state();
    assert_eq!(state.len(), 43);
    assert!(is_base64url(&state));
    assert_ne!(new_state(), state);
}

#[test]
fn the_authorization_url_carries_every_parameter() {
    let url = authorization_url(
        CLIENT.id,
        "http://127.0.0.1:53122",
        "st-ate_1",
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
        "me+otp@example.com",
    );
    let query = url
        .strip_prefix("https://accounts.google.com/o/oauth2/v2/auth?")
        .unwrap();
    assert!(query.contains("&login_hint=me%2Botp%40example.com"));
    let pairs: Vec<(String, String)> = form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    let expected = [
        ("response_type", "code"),
        ("client_id", "123-abc.apps.googleusercontent.com"),
        ("redirect_uri", "http://127.0.0.1:53122"),
        ("scope", "https://www.googleapis.com/auth/gmail.modify"),
        ("state", "st-ate_1"),
        (
            "code_challenge",
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
        ),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("login_hint", "me+otp@example.com"),
    ]
    .map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(pairs, expected);
}

#[test]
fn token_request_forms() {
    assert_eq!(
        exchange_form(
            &CLIENT,
            &secret("4/0Ab_cd+ef"),
            "verifier",
            "http://127.0.0.1:9"
        ),
        form(&[
            ("grant_type", "authorization_code"),
            ("code", "4/0Ab_cd+ef"),
            ("client_id", "123-abc.apps.googleusercontent.com"),
            ("client_secret", "s3cr&t+x"),
            ("redirect_uri", "http://127.0.0.1:9"),
            ("code_verifier", "verifier"),
        ])
    );
    assert_eq!(
        refresh_form(&CLIENT, &secret("1//rt")),
        form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", "1//rt"),
            ("client_id", "123-abc.apps.googleusercontent.com"),
            ("client_secret", "s3cr&t+x"),
        ])
    );
    assert_eq!(revoke_form(&secret("1//rt")), form(&[("token", "1//rt")]));
}

#[test]
fn a_code_exchange_grant() {
    let body = br#"{"access_token": "ya29.a0Af", "expires_in": 3599, "refresh_token": "1//0g-rt",
        "scope": "openid https://www.googleapis.com/auth/gmail.modify", "token_type": "Bearer"}"#;
    assert_eq!(
        token_response(200, body),
        Ok(Grant {
            access_token: secret("ya29.a0Af"),
            expires_in: Duration::from_secs(3599),
            refresh_token: Some(secret("1//0g-rt")),
            scope: "openid https://www.googleapis.com/auth/gmail.modify".to_owned(),
        })
    );
}

#[test]
fn a_refresh_grant_without_a_refresh_token() {
    let body = br#"{"access_token": "ya29.b", "expires_in": 3599, "token_type": "Bearer"}"#;
    assert_eq!(
        token_response(200, body),
        Ok(Grant {
            access_token: secret("ya29.b"),
            expires_in: Duration::from_secs(3599),
            refresh_token: None,
            scope: String::new(),
        })
    );
}

#[test]
fn the_gmail_scope_in_the_granted_scopes() {
    assert!(grants_gmail(
        "openid https://www.googleapis.com/auth/gmail.modify email"
    ));
    assert!(grants_gmail("https://www.googleapis.com/auth/gmail.modify"));
    for lacking in [
        "",
        "openid email",
        "https://www.googleapis.com/auth/gmail.readonly",
        "https://www.googleapis.com/auth/gmail.modifyx",
    ] {
        assert!(!grants_gmail(lacking), "{lacking:?}");
    }
}

#[test]
fn token_refusals() {
    for (status, body, expected) in [
        (
            400,
            r#"{"error": "invalid_grant", "error_description": "Token has been expired or revoked."}"#,
            TokenError::InvalidGrant {
                description: "Token has been expired or revoked.".to_owned(),
            },
        ),
        (
            400,
            r#"{"error": "invalid_grant"}"#,
            TokenError::InvalidGrant {
                description: String::new(),
            },
        ),
        (
            401,
            r#"{"error": "invalid_client", "error_description": "Unauthorized"}"#,
            TokenError::InvalidClient {
                description: "Unauthorized".to_owned(),
            },
        ),
        (
            400,
            r#"{"error": "unauthorized_client"}"#,
            TokenError::InvalidClient {
                description: String::new(),
            },
        ),
        (
            400,
            r#"{"error": "invalid_request", "error_description": "Missing code verifier."}"#,
            TokenError::Other {
                status: 400,
                error: "invalid_request".to_owned(),
                description: "Missing code verifier.".to_owned(),
            },
        ),
    ] {
        assert_eq!(
            token_response(status, body.as_bytes()),
            Err(expected),
            "{body}"
        );
    }
}

#[test]
fn unreadable_token_answers() {
    for (status, body) in [
        (502, "<html>Bad Gateway</html>"),
        (500, "{}"),
        (200, "{}"),
        (200, "not json"),
        (200, r#"{"access_token": "a"}"#),
        (200, r#"{"expires_in": 3599}"#),
        (200, r#"{"error": "invalid_grant"}"#),
    ] {
        assert_eq!(
            token_response(status, body.as_bytes()),
            Err(TokenError::Unreadable { status }),
            "{status} {body}"
        );
    }
}
