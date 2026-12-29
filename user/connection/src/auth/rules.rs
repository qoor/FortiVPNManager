use std::time::{Duration, SystemTime};

use fvm_user_protocol::service::{
    GoogleAccountState, GoogleError, GoogleFailure, OtpFailureReason, VpnAccountState,
};

use super::gmail_api::ApiError;
use super::oauth::TokenError;

/// How long an OTP stays valid from when the gateway asked for it
/// (`docs/ai/domain_knowledge/user/auth.md`); also how long a Google request may take outside an
/// OTP wait.
pub(super) const OTP_VALIDITY: Duration = Duration::from_secs(60);
/// How often the mailbox is checked while an OTP is waited for.
pub(super) const CHECK_INTERVAL: Duration = Duration::from_millis(500);
/// How much earlier than the request, by Google's clock, an OTP mail may have arrived: the
/// resolution of the clock Google gives in the HTTP Date header.
pub(super) const CLOCK_MARGIN: Duration = Duration::from_secs(1);
/// How long before it expires an access token is refreshed, so that it does not expire during an
/// OTP wait.
pub(super) const TOKEN_MARGIN: Duration = OTP_VALIDITY;

/// The secret store's service of the VPN passwords.
pub(super) const VPN_PASSWORD_SERVICE: &str = "FortiVPNManager/vpn-password";
/// The secret store's service of the Google tokens.
pub(super) const GOOGLE_TOKEN_SERVICE: &str = "FortiVPNManager/google-token";

/// Where a secret is kept in the secret store of the OS.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct SecretItem {
    pub service: &'static str,
    pub account: String,
}

/// The item of the VPN password of `username` at `host`; None while either is not set.
pub(super) fn vpn_password_item(username: &str, host: &str) -> Option<SecretItem> {
    (!username.is_empty() && !host.is_empty()).then(|| SecretItem {
        service: VPN_PASSWORD_SERVICE,
        account: format!("{username}@{host}"),
    })
}

/// The item of the Google token of `gmail_address`; None while it is not set. Gmail addresses
/// are taken in any case, so the item is named by the address in lower case.
pub(super) fn google_token_item(gmail_address: &str) -> Option<SecretItem> {
    (!gmail_address.is_empty()).then(|| SecretItem {
        service: GOOGLE_TOKEN_SERVICE,
        account: gmail_address.to_lowercase(),
    })
}

/// Whether nothing the accounts need is missing: the user name, the VPN password kept for it, the
/// Gmail address, the built-in client, and the Google token kept for the address, which a sign-in
/// open in the browser leaves in place.
pub(super) fn accounts_complete(
    vpn: &VpnAccountState,
    google: &GoogleAccountState,
    token_kept: bool,
) -> bool {
    !vpn.username_missing
        && vpn.password_kept
        && !google.gmail_address_missing
        && !google.client_missing
        && token_kept
}

/// How a failed refresh of the access token counts: a token Google no longer takes, the client
/// refused, or an error that may pass.
pub(super) fn refresh_failure(status: u16, error: TokenError) -> GoogleFailure {
    match error {
        TokenError::InvalidGrant { description } => {
            GoogleFailure::TokenInvalid(google_error(status, "invalid_grant", &description))
        }
        TokenError::InvalidClient { description } => {
            GoogleFailure::ClientRefused(google_error(status, "invalid_client", &description))
        }
        error => exchange_failure(status, error),
    }
}

/// How a failed exchange of the sign-in's code counts: the client refused, or an error, as
/// there is no kept token for Google to stop taking.
pub(super) fn exchange_failure(status: u16, error: TokenError) -> GoogleFailure {
    match error {
        TokenError::InvalidClient { description } => {
            GoogleFailure::ClientRefused(google_error(status, "invalid_client", &description))
        }
        TokenError::InvalidGrant { description } => {
            GoogleFailure::Failed(google_error(status, "invalid_grant", &description))
        }
        TokenError::Other {
            status,
            error,
            description,
        } => GoogleFailure::Failed(google_error(status, &error, &description)),
        TokenError::Unreadable { status } => GoogleFailure::Failed(unreadable(status)),
    }
}

/// How a failed Gmail API request counts. None for an access token the API did not take that
/// was not just refreshed: it is refreshed and the request tried again.
pub(super) fn api_failure(
    status: u16,
    error: ApiError,
    fresh_token: bool,
) -> Option<GoogleFailure> {
    Some(match error {
        ApiError::Unauthorized if !fresh_token => return None,
        ApiError::Unauthorized => {
            GoogleFailure::ApiRefused(google_error(status, "unauthorized", ""))
        }
        ApiError::Refused {
            reason,
            description,
        } => GoogleFailure::ApiRefused(google_error(status, &reason, &description)),
        ApiError::RateLimited { description } => {
            GoogleFailure::Failed(google_error(status, "", &description))
        }
        ApiError::Failed {
            status,
            description,
        } => GoogleFailure::Failed(google_error(status, "", &description)),
        ApiError::Unreadable { status } => GoogleFailure::Failed(unreadable(status)),
    })
}

/// Whether the failure ends an OTP wait at once, as checking again would fail the same way.
pub(super) fn ends_otp_wait(failure: &GoogleFailure) -> bool {
    matches!(
        failure,
        GoogleFailure::TokenInvalid(_)
            | GoogleFailure::ClientRefused(_)
            | GoogleFailure::ApiRefused(_)
    )
}

/// Whether a failed check of the mailbox leaves the result of the one before it standing: the end
/// of the OTP's time cut it off, and it was not the first.
pub(super) fn keeps_last_result(checks: u32, ended_in_time: bool) -> bool {
    checks > 1 && !ended_in_time
}

/// Why no OTP was got when its time ran out: the last check of the mailbox failed, an OTP mail
/// is in the spam folder, or none arrived.
pub(super) fn otp_end_reason(
    last_check_failure: Option<GoogleFailure>,
    in_spam: bool,
) -> OtpFailureReason {
    match last_check_failure {
        Some(failure) => OtpFailureReason::Google(failure),
        None if in_spam => OtpFailureReason::InSpam,
        None => OtpFailureReason::NotArrived,
    }
}

/// The device's clock and Google's, read from one answer of Google.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Clocks {
    /// When the answer came, by the device's clock.
    pub device: SystemTime,
    /// The answer's HTTP Date.
    pub google: SystemTime,
}

/// `at`, a time by the device's clock, by Google's clock.
pub(super) fn by_google_clock(clocks: Clocks, at: SystemTime) -> SystemTime {
    match clocks.google.duration_since(clocks.device) {
        Ok(ahead) => at + ahead,
        Err(behind) => at - behind.duration(),
    }
}

/// The earliest arrival, by Google's clock, of an OTP mail for a request made at `asked_at` by
/// the device's clock.
pub(super) fn earliest_arrival(clocks: Clocks, asked_at: SystemTime) -> SystemTime {
    by_google_clock(clocks, asked_at) - CLOCK_MARGIN
}

/// The log line of how long the OTP mail took to arrive after the request, and to be found
/// after it arrived, all by Google's clock.
pub(super) fn timing_line(
    asked_at: SystemTime,
    arrived_at: SystemTime,
    found_at: SystemTime,
    checks: u32,
) -> String {
    let seconds = |from: SystemTime, to: SystemTime| {
        to.duration_since(from).unwrap_or_default().as_secs_f64()
    };
    let noun = if checks == 1 { "check" } else { "checks" };
    format!(
        "OTP mail in Gmail {:.1}s after the request, found {:.1}s after it arrived ({checks} {noun})",
        seconds(asked_at, arrived_at),
        seconds(arrived_at, found_at),
    )
}

fn google_error(status: u16, error: &str, description: &str) -> GoogleError {
    let text = match (error.is_empty(), description.is_empty()) {
        (_, true) => error.to_owned(),
        (true, false) => description.to_owned(),
        (false, false) => format!("{error}: {description}"),
    };
    GoogleError { status, text }
}

fn unreadable(status: u16) -> GoogleError {
    google_error(status, "", "an answer the app cannot read")
}

#[cfg(test)]
mod tests;
