use std::time::UNIX_EPOCH;

use fvm_user_protocol::service::{GoogleLink, GoogleLinkFailure, PasswordSaveFailure};

use super::*;

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000 + seconds)
}

fn at_millis(millis: u64) -> SystemTime {
    at(0) + Duration::from_millis(millis)
}

fn error(status: u16, text: &str) -> GoogleError {
    GoogleError {
        status,
        text: text.into(),
    }
}

fn complete_vpn() -> VpnAccountState {
    VpnAccountState {
        username_missing: false,
        password_kept: true,
        save_failure: None,
    }
}

fn complete_google() -> GoogleAccountState {
    GoogleAccountState {
        gmail_address_missing: false,
        client_missing: false,
        link: GoogleLink::Linked,
        last_failure: None,
        otp_preparation_failure: None,
    }
}

#[test]
fn the_vpn_password_is_kept_per_user_at_the_server() {
    assert_eq!(
        vpn_password_item("alice", "vpn.example.com"),
        Some(SecretItem {
            service: "FortiVPNManager/vpn-password",
            account: "alice@vpn.example.com".into(),
        })
    );
    assert_eq!(vpn_password_item("", "vpn.example.com"), None);
    assert_eq!(vpn_password_item("alice", ""), None);
}

#[test]
fn the_google_token_is_kept_per_address_in_lower_case() {
    assert_eq!(
        google_token_item("Alice.OTP@Example.com"),
        Some(SecretItem {
            service: "FortiVPNManager/google-token",
            account: "alice.otp@example.com".into(),
        })
    );
    assert_eq!(google_token_item(""), None);
}

#[test]
fn the_accounts_are_complete_with_nothing_missing() {
    assert!(accounts_complete(&complete_vpn(), &complete_google(), true));
}

#[test]
fn each_missing_item_leaves_the_accounts_incomplete() {
    let vpn_changes: [fn(&mut VpnAccountState); 2] = [
        |vpn| vpn.username_missing = true,
        |vpn| vpn.password_kept = false,
    ];
    for change in vpn_changes {
        let mut vpn = complete_vpn();
        change(&mut vpn);
        assert!(
            !accounts_complete(&vpn, &complete_google(), true),
            "{vpn:?}"
        );
    }
    let google_changes: [fn(&mut GoogleAccountState); 2] = [
        |google| google.gmail_address_missing = true,
        |google| google.client_missing = true,
    ];
    for change in google_changes {
        let mut google = complete_google();
        change(&mut google);
        assert!(
            !accounts_complete(&complete_vpn(), &google, true),
            "{google:?}"
        );
    }
    assert!(!accounts_complete(
        &complete_vpn(),
        &complete_google(),
        false
    ));
}

#[test]
fn a_sign_in_open_in_the_browser_leaves_the_accounts_complete_by_the_kept_token() {
    let mut google = complete_google();
    google.link = GoogleLink::SigningIn;
    assert!(accounts_complete(&complete_vpn(), &google, true));
    assert!(!accounts_complete(&complete_vpn(), &google, false));
}

#[test]
fn failures_on_record_leave_the_accounts_complete() {
    let mut vpn = complete_vpn();
    vpn.save_failure = Some(PasswordSaveFailure::NoAccount);
    let mut google = complete_google();
    google.last_failure = Some(GoogleLinkFailure::Cancelled);
    google.otp_preparation_failure = Some(GoogleFailure::Unreachable("offline".into()));
    assert!(accounts_complete(&vpn, &google, true));
}

#[test]
fn a_refresh_google_no_longer_takes_is_an_invalid_token() {
    assert_eq!(
        refresh_failure(
            400,
            TokenError::InvalidGrant {
                description: "Token has been expired or revoked.".into(),
            },
        ),
        GoogleFailure::TokenInvalid(error(
            400,
            "invalid_grant: Token has been expired or revoked."
        ))
    );
}

#[test]
fn a_refused_client_is_neither_an_invalid_token_nor_a_passing_error() {
    let refused = || TokenError::InvalidClient {
        description: "The OAuth client was not found.".into(),
    };
    assert_eq!(
        refresh_failure(401, refused()),
        GoogleFailure::ClientRefused(error(
            401,
            "invalid_client: The OAuth client was not found."
        ))
    );
    assert_eq!(
        exchange_failure(401, refused()),
        GoogleFailure::ClientRefused(error(
            401,
            "invalid_client: The OAuth client was not found."
        ))
    );
}

#[test]
fn other_token_errors_may_pass() {
    for failure in [
        refresh_failure(
            503,
            TokenError::Other {
                status: 503,
                error: "temporarily_unavailable".into(),
                description: String::new(),
            },
        ),
        exchange_failure(
            503,
            TokenError::Other {
                status: 503,
                error: "temporarily_unavailable".into(),
                description: String::new(),
            },
        ),
    ] {
        assert_eq!(
            failure,
            GoogleFailure::Failed(error(503, "temporarily_unavailable"))
        );
    }
    assert_eq!(
        refresh_failure(200, TokenError::Unreadable { status: 200 }),
        GoogleFailure::Failed(error(200, "an answer the app cannot read"))
    );
}

#[test]
fn a_code_google_no_longer_takes_is_no_invalid_token() {
    assert_eq!(
        exchange_failure(
            400,
            TokenError::InvalidGrant {
                description: "Bad Request".into(),
            },
        ),
        GoogleFailure::Failed(error(400, "invalid_grant: Bad Request"))
    );
}

#[test]
fn an_access_token_the_api_does_not_take_is_refreshed_once() {
    assert_eq!(api_failure(401, ApiError::Unauthorized, false), None);
    assert_eq!(
        api_failure(401, ApiError::Unauthorized, true),
        Some(GoogleFailure::ApiRefused(error(401, "unauthorized")))
    );
}

#[test]
fn a_refused_api_request_is_no_invalid_token() {
    assert_eq!(
        api_failure(
            403,
            ApiError::Refused {
                reason: "accessNotConfigured".into(),
                description: "Gmail API has not been used in project 1.".into(),
            },
            false,
        ),
        Some(GoogleFailure::ApiRefused(error(
            403,
            "accessNotConfigured: Gmail API has not been used in project 1."
        )))
    );
}

#[test]
fn rate_limits_server_errors_and_unexpected_answers_may_pass() {
    for (status, api_error, text) in [
        (
            429,
            ApiError::RateLimited {
                description: "Too many requests".into(),
            },
            "Too many requests",
        ),
        (
            403,
            ApiError::RateLimited {
                description: "User-rate limit exceeded.".into(),
            },
            "User-rate limit exceeded.",
        ),
        (
            503,
            ApiError::Failed {
                status: 503,
                description: "Backend Error".into(),
            },
            "Backend Error",
        ),
        (
            200,
            ApiError::Unreadable { status: 200 },
            "an answer the app cannot read",
        ),
    ] {
        assert_eq!(
            api_failure(status, api_error, false),
            Some(GoogleFailure::Failed(error(status, text)))
        );
    }
}

#[test]
fn only_refusals_end_an_otp_wait_at_once() {
    for (failure, ends) in [
        (
            GoogleFailure::TokenInvalid(error(400, "invalid_grant")),
            true,
        ),
        (
            GoogleFailure::ClientRefused(error(401, "invalid_client")),
            true,
        ),
        (GoogleFailure::ApiRefused(error(403, "forbidden")), true),
        (GoogleFailure::Failed(error(503, "Backend Error")), false),
        (GoogleFailure::Unreachable("timed out".into()), false),
    ] {
        assert_eq!(ends_otp_wait(&failure), ends, "{failure:?}");
    }
}

#[test]
fn a_check_cut_off_by_the_end_of_the_wait_keeps_the_result_before_it() {
    assert!(keeps_last_result(2, false));
    assert!(!keeps_last_result(2, true));
    assert!(!keeps_last_result(1, false));
    assert!(!keeps_last_result(1, true));
}

#[test]
fn an_otp_wait_that_ran_out_ends_by_its_last_check() {
    let failed = GoogleFailure::Unreachable("timed out".into());
    assert_eq!(
        otp_end_reason(Some(failed.clone()), true),
        OtpFailureReason::Google(failed)
    );
    assert_eq!(otp_end_reason(None, true), OtpFailureReason::InSpam);
    assert_eq!(otp_end_reason(None, false), OtpFailureReason::NotArrived);
}

#[test]
fn times_are_moved_to_googles_clock() {
    for (device, google, expected) in [
        (at(100), at(100), at(10)),
        (at(100), at(103), at(13)),
        (at(103), at(100), at(7)),
    ] {
        let clocks = Clocks { device, google };
        assert_eq!(by_google_clock(clocks, at(10)), expected, "{clocks:?}");
    }
}

#[test]
fn the_earliest_arrival_is_a_second_before_the_request_by_googles_clock() {
    let clocks = Clocks {
        device: at(100),
        google: at(98),
    };
    assert_eq!(earliest_arrival(clocks, at(50)), at(47));
}

#[test]
fn the_timing_line_tells_the_arrival_and_the_finding() {
    assert_eq!(
        timing_line(at(0), at_millis(1_700), at_millis(5_900), 10),
        "OTP mail in Gmail 1.7s after the request, found 4.2s after it arrived (10 checks)"
    );
    assert_eq!(
        timing_line(at(5), at(3), at(4), 1),
        "OTP mail in Gmail 0.0s after the request, found 1.0s after it arrived (1 check)"
    );
}
