use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fvm_user_protocol::ui::Secret;
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

pub(super) const AUTHORIZATION_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub(super) const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub(super) const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
/// Reading, labeling and trashing mails; no permanent deletion and no settings.
pub(super) const SCOPE: &str = "https://www.googleapis.com/auth/gmail.modify";

/// The app's OAuth client of the "Desktop app" type. Its secret is not confidential for such a
/// client, as PKCE protects the sign-in.
pub(super) struct Client<'a> {
    pub id: &'a str,
    pub secret: &'a str,
}

/// The verifier the app keeps until the token exchange, and its challenge for the browser
/// (RFC 7636).
pub(super) struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

/// A verifier of 32 random bytes, 43 characters in base64url.
pub(super) fn new_pkce() -> Pkce {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).expect("the OS gives random bytes");
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    let challenge = challenge(&verifier);
    Pkce {
        verifier,
        challenge,
    }
}

/// BASE64URL(SHA256(verifier)), the S256 method.
pub(super) fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

/// The unguessable value that ties Google's answer to this sign-in: 32 random bytes in base64url.
pub(super) fn new_state() -> String {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).expect("the OS gives random bytes");
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The browser URL that starts the consent. Offline access with forced consent makes Google give a
/// refresh token every time; `login_hint` preselects the expected account.
pub(super) fn authorization_url(
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
    login_hint: &str,
) -> String {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", SCOPE)
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("login_hint", login_hint)
        .finish();
    format!("{AUTHORIZATION_URL}?{query}")
}

/// The token request that exchanges the authorization code. `redirect_uri` repeats the one of the
/// authorization URL exactly.
pub(super) fn exchange_form(
    client: &Client<'_>,
    code: &Secret,
    verifier: &str,
    redirect_uri: &str,
) -> Vec<(&'static str, String)> {
    vec![
        ("grant_type", "authorization_code".to_owned()),
        ("code", code.expose().to_owned()),
        ("client_id", client.id.to_owned()),
        ("client_secret", client.secret.to_owned()),
        ("redirect_uri", redirect_uri.to_owned()),
        ("code_verifier", verifier.to_owned()),
    ]
}

/// The token request that gets a fresh access token.
pub(super) fn refresh_form(
    client: &Client<'_>,
    refresh_token: &Secret,
) -> Vec<(&'static str, String)> {
    vec![
        ("grant_type", "refresh_token".to_owned()),
        ("refresh_token", refresh_token.expose().to_owned()),
        ("client_id", client.id.to_owned()),
        ("client_secret", client.secret.to_owned()),
    ]
}

/// The revocation request; revoking a refresh token revokes its access tokens too.
pub(super) fn revoke_form(token: &Secret) -> Vec<(&'static str, String)> {
    vec![("token", token.expose().to_owned())]
}

/// A successful answer of the token endpoint.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct Grant {
    pub access_token: Secret,
    pub expires_in: Duration,
    /// Given for the code exchange; usually not on a refresh.
    pub refresh_token: Option<Secret>,
    /// The scopes granted, separated by spaces; empty when the answer leaves them out.
    pub scope: String,
}

/// Why the token endpoint refused (RFC 6749 §5.2), or answered something unusable.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) enum TokenError {
    /// The refresh token was revoked or expired, or the code is invalid or used.
    InvalidGrant { description: String },
    /// A wrong client ID or secret, or a deleted client; also `unauthorized_client`.
    InvalidClient { description: String },
    /// Any other OAuth error, such as `invalid_request`.
    Other {
        status: u16,
        error: String,
        description: String,
    },
    /// An answer that is neither a token nor an OAuth error, such as a 5xx page.
    Unreadable { status: u16 },
}

/// Reads an answer of the token endpoint, for the code exchange and for a refresh.
pub(super) fn token_response(status: u16, body: &[u8]) -> Result<Grant, TokenError> {
    #[derive(Deserialize)]
    struct Success {
        access_token: String,
        expires_in: u64,
        refresh_token: Option<String>,
        #[serde(default)]
        scope: String,
    }

    #[derive(Deserialize)]
    struct Refusal {
        error: String,
        #[serde(default)]
        error_description: String,
    }

    if (200..300).contains(&status) {
        let success = serde_json::from_slice::<Success>(body)
            .map_err(|_| TokenError::Unreadable { status })?;
        return Ok(Grant {
            access_token: Secret::new(success.access_token),
            expires_in: Duration::from_secs(success.expires_in),
            refresh_token: success.refresh_token.map(Secret::new),
            scope: success.scope,
        });
    }
    let Ok(Refusal {
        error,
        error_description: description,
    }) = serde_json::from_slice(body)
    else {
        return Err(TokenError::Unreadable { status });
    };
    Err(match error.as_str() {
        "invalid_grant" => TokenError::InvalidGrant { description },
        "invalid_client" | "unauthorized_client" => TokenError::InvalidClient { description },
        _ => TokenError::Other {
            status,
            error,
            description,
        },
    })
}

/// Whether the granted scopes include `SCOPE`; Google grants fewer than asked when the user
/// unticks one.
pub(super) fn grants_gmail(scope: &str) -> bool {
    scope.split(' ').any(|granted| granted == SCOPE)
}

#[cfg(test)]
mod tests;
