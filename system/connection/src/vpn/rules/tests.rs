use std::net::Ipv4Addr;
use std::sync::mpsc;

use fvm_common_base::protocol::{Credential, TunnelSetupStep};
use fvm_system_openconnect::Commands;
use fvm_system_protocol::service::TunnelSetupFailure;

use super::*;
use crate::vpn::{Facts, Setup, Stop};

const PIN: &str = "pin-sha256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3A=";
const ALICE: u32 = 501;
const BOB: u32 = 502;

fn settings() -> SessionSettings {
    SessionSettings {
        host: "vpn.example.com".to_owned(),
        port: 443,
        realm: None,
        username: "alice".to_owned(),
        password: "password".to_owned(),
        certificates: vec![PIN.to_owned()],
        dtls: false,
    }
}

fn session(id: u64, user: u32) -> Session {
    Session {
        id: SessionId(id),
        user,
        app: AppId(u64::from(user)),
        replacing: None,
        stage: SessionStage::Started,
        otp: Otp::NotAsked,
        tunnel_address: None,
        tunnel: None,
        stop: None,
        facts: Facts::default(),
        commands: Commands::new(),
        otp_sender: mpsc::channel().0,
    }
}

fn connected(id: u64, user: u32) -> Session {
    let mut session = session(id, user);
    session.stage = SessionStage::Connected;
    session.tunnel_address = Some(Ipv4Addr::new(10, 212, 134, 200));
    session.tunnel = Some(ConnectedTunnel {
        address: Ipv4Addr::new(10, 212, 134, 200),
        since: 1_795_943_405_161,
    });
    session
}

fn stopping(mut session: Session, by: EndedBy, deadline: Instant) -> Session {
    session.stop = Some(Stop { by, deadline });
    session
}

fn reason<T>(decided: Result<T, Refused>) -> Option<RefusalReason> {
    decided.err().map(|refused| refused.answer.reason)
}

#[test]
fn a_connect_request_is_taken_only_while_no_session_is_active() {
    assert!(connect(&[], &settings()).is_ok());
    let at = Instant::now();
    for active in [
        session(42, ALICE),
        connected(42, BOB),
        stopping(connected(42, ALICE), EndedBy::Request, at),
    ] {
        assert_eq!(
            reason(connect(&[active], &settings())),
            Some(RefusalReason::OtherSession)
        );
    }
}

#[test]
fn a_request_with_a_value_that_is_not_valid_names_the_value() {
    let mut wrong = settings();
    wrong.host = "https://vpn.example.com".to_owned();
    let refused = connect(&[connected(42, ALICE)], &wrong).err().unwrap();
    assert_eq!(
        refused.answer,
        VpnRefusal {
            reason: RefusalReason::InvalidValue,
            value: Some(RequestValue::Host),
            index: None,
        }
    );
    assert_eq!(
        refused.why,
        "the host is not a host name or an IPv4 address"
    );
    let mut wrong = settings();
    wrong.certificates.push("sha256:abc".to_owned());
    let refused = refresh(&[connected(42, ALICE)], ALICE, SessionId(42), &wrong)
        .err()
        .unwrap();
    assert_eq!(refused.answer.value, Some(RequestValue::Certificate));
    assert_eq!(refused.answer.index, Some(1));
}

#[test]
fn a_refresh_request_is_taken_for_a_connected_session_of_the_user() {
    let at = Instant::now();
    let sessions = [connected(42, ALICE)];
    assert!(refresh(&sessions, ALICE, SessionId(42), &settings()).is_ok());
    for (sessions, user, replacing, expected) in [
        (
            vec![connected(42, ALICE)],
            BOB,
            42,
            RefusalReason::SessionUnavailable,
        ),
        (
            vec![connected(42, ALICE)],
            ALICE,
            41,
            RefusalReason::SessionUnavailable,
        ),
        (
            vec![connected(42, ALICE), session(43, ALICE)],
            ALICE,
            42,
            RefusalReason::OtherSession,
        ),
        (
            vec![
                stopping(connected(42, ALICE), EndedBy::Request, at),
                connected(43, ALICE),
            ],
            ALICE,
            43,
            RefusalReason::OtherSession,
        ),
        (
            vec![
                connected(42, ALICE),
                stopping(session(43, ALICE), EndedBy::Request, at),
            ],
            ALICE,
            42,
            RefusalReason::OtherSession,
        ),
        (
            vec![session(43, ALICE)],
            ALICE,
            43,
            RefusalReason::SessionUnavailable,
        ),
        (
            vec![stopping(connected(42, ALICE), EndedBy::Request, at)],
            ALICE,
            42,
            RefusalReason::SessionUnavailable,
        ),
    ] {
        assert_eq!(
            reason(refresh(&sessions, user, SessionId(replacing), &settings())),
            Some(expected),
            "{user} {replacing}"
        );
    }
}

#[test]
fn a_disconnect_request_stops_an_active_session_of_the_user_once() {
    let at = Instant::now();
    let sessions = [
        session(43, ALICE),
        stopping(connected(42, ALICE), EndedBy::Request, at),
    ];
    assert_eq!(
        disconnect(&sessions, ALICE, SessionId(43)).ok(),
        Some(Disconnect::Stop)
    );
    assert_eq!(
        disconnect(&sessions, ALICE, SessionId(42)).ok(),
        Some(Disconnect::AlreadyStopping)
    );
    for (user, session) in [(BOB, 43), (ALICE, 44)] {
        assert_eq!(
            reason(disconnect(&sessions, user, SessionId(session))),
            Some(RefusalReason::SessionUnavailable)
        );
    }
}

#[test]
fn an_otp_is_taken_once_for_a_session_of_the_user_that_waits_for_it() {
    let mut waiting = session(43, ALICE);
    waiting.otp = Otp::Waiting;
    let sessions = [waiting];
    assert!(submit_otp(&sessions, ALICE, SessionId(43), "123456").is_ok());
    let refused = submit_otp(&sessions, ALICE, SessionId(43), "")
        .err()
        .unwrap();
    assert_eq!(refused.answer.value, Some(RequestValue::Otp));
    assert_eq!(
        reason(submit_otp(&sessions, BOB, SessionId(43), "123456")),
        Some(RefusalReason::SessionUnavailable)
    );
    let at = Instant::now();
    for otp in [Otp::NotAsked, Otp::Given] {
        let mut asked = session(43, ALICE);
        asked.otp = otp;
        assert_eq!(
            reason(submit_otp(&[asked], ALICE, SessionId(43), "123456")),
            Some(RefusalReason::SessionUnavailable)
        );
    }
    let mut cancelled = stopping(session(43, ALICE), EndedBy::Request, at);
    cancelled.otp = Otp::Waiting;
    assert_eq!(
        reason(submit_otp(&[cancelled], ALICE, SessionId(43), "123456")),
        Some(RefusalReason::SessionUnavailable)
    );
}

#[test]
fn the_sessions_to_stop_are_those_not_stopping_yet() {
    let at = Instant::now();
    let ids = |ids: &[u64]| ids.iter().copied().map(SessionId).collect::<Vec<_>>();
    let refreshing = [connected(42, ALICE), session(43, ALICE)];
    assert_eq!(user_sessions_to_stop(&refreshing, ALICE), ids(&[42, 43]));
    assert_eq!(user_sessions_to_stop(&refreshing, BOB), ids(&[]));
    assert_eq!(
        connections_to_cancel(&refreshing, AppId(u64::from(ALICE))),
        ids(&[43])
    );
    assert_eq!(
        connections_to_cancel(&refreshing, AppId(u64::from(BOB))),
        ids(&[])
    );
    assert_eq!(all_to_stop(&refreshing), ids(&[42, 43]));
    let replaced = [
        stopping(connected(42, ALICE), EndedBy::Request, at),
        connected(43, ALICE),
    ];
    assert_eq!(user_sessions_to_stop(&replaced, ALICE), ids(&[43]));
    assert_eq!(all_to_stop(&replaced), ids(&[43]));
}

#[test]
fn the_user_is_told_only_their_own_sessions_and_where_each_is() {
    let at = Instant::now();
    let sessions = [
        stopping(connected(42, ALICE), EndedBy::Request, at),
        session(43, ALICE),
    ];
    let listed = listed(&sessions, ALICE);
    let states: Vec<_> = listed
        .iter()
        .map(|session| (session.session, session.state, session.tunnel.is_some()))
        .collect();
    assert_eq!(
        states,
        [
            (SessionId(42), SessionState::Stopping, true),
            (SessionId(43), SessionState::Connecting, false),
        ]
    );
    assert_eq!(listed_states(&sessions, BOB), []);
    assert_eq!(
        listed_states(&[connected(43, ALICE)], ALICE),
        [SessionState::Connected]
    );
}

fn listed_states(sessions: &[Session], user: u32) -> Vec<SessionState> {
    listed(sessions, user)
        .iter()
        .map(|session| session.state)
        .collect()
}

#[test]
fn a_session_is_numbered_by_the_tenths_of_a_second_since_2026() {
    let start = UNIX_EPOCH + Duration::from_secs(SECONDS_TO_2026);
    let at = start + Duration::from_hours(8026);
    assert_eq!(next_id(None, at), SessionId(288_936_000));
    assert_eq!(SessionId(288_936_000).to_string(), "0288936000");
    assert_eq!(
        next_id(None, at + Duration::from_millis(1250)),
        SessionId(288_936_012)
    );
}

#[test]
fn a_session_numbered_no_later_than_the_last_one_takes_the_next_number() {
    let start = UNIX_EPOCH + Duration::from_secs(SECONDS_TO_2026);
    let at = start + Duration::from_millis(1250);
    assert_eq!(next_id(Some(SessionId(12)), at), SessionId(13));
    assert_eq!(next_id(Some(SessionId(20)), at), SessionId(21));
    assert_eq!(next_id(Some(SessionId(11)), at), SessionId(12));
    assert_eq!(next_id(Some(SessionId(5)), UNIX_EPOCH), SessionId(6));
}

#[test]
fn a_session_is_connecting_until_its_tunnel_is_up() {
    let sessions = [session(43, ALICE), connected(42, ALICE)];
    assert!(connecting(&sessions, SessionId(43)));
    assert!(!connecting(&sessions, SessionId(42)));
    assert!(!connecting(&sessions, SessionId(44)));
}

#[test]
fn a_stage_counts_only_when_it_is_further() {
    let mut reached = session(43, ALICE);
    reached.stage = SessionStage::OtpPrompted;
    assert!(advanced(&reached, SessionStage::Authenticated));
    assert!(!advanced(&reached, SessionStage::OtpPrompted));
    assert!(!advanced(&reached, SessionStage::GatewayConnected));
}

#[test]
fn the_tunnel_settings_are_applied_only_for_a_session_not_stopping() {
    let at = Instant::now();
    assert!(settings_wanted(&session(43, ALICE)));
    assert!(!settings_wanted(&stopping(
        session(43, ALICE),
        EndedBy::Request,
        at
    )));
}

fn outcome(session: u64, failure: Option<TunnelSetupStep>) -> TunnelSetupOutcome {
    TunnelSetupOutcome {
        session: SessionId(session),
        failure: failure.map(|step| TunnelSetupFailure {
            step,
            error: "failed".to_owned(),
        }),
    }
}

fn asked(id: u64, replacing: Option<u64>) -> Session {
    let mut session = session(id, ALICE);
    session.replacing = replacing.map(SessionId);
    session.tunnel_address = Some(Ipv4Addr::new(10, 212, 134, 200));
    session
}

/// The tunnel settings asked to be applied for `session`, which replaces `replacing`.
fn setup(session: u64, replacing: Option<u64>) -> Setup {
    Setup {
        session: SessionId(session),
        replacing: replacing.map(SessionId),
    }
}

#[test]
fn a_session_whose_tunnel_settings_were_applied_is_connected() {
    let setups = [setup(43, None)];
    assert_eq!(
        setup_done(&[asked(43, None)], &setups, &outcome(43, None)),
        SetupDone::Connected { stop: None }
    );
    assert_eq!(
        setup_done(
            &[asked(43, None)],
            &setups,
            &outcome(43, Some(TunnelSetupStep::Dns))
        ),
        SetupDone::Failed
    );
}

#[test]
fn a_replacement_that_is_connected_stops_the_session_it_replaces_while_that_one_is_up() {
    let at = Instant::now();
    let setups = [setup(43, Some(42))];
    assert_eq!(
        setup_done(
            &[connected(42, ALICE), asked(43, Some(42))],
            &setups,
            &outcome(43, None)
        ),
        SetupDone::Connected {
            stop: Some(SessionId(42))
        }
    );
    assert_eq!(
        setup_done(&[asked(43, Some(42))], &setups, &outcome(43, None)),
        SetupDone::Connected { stop: None }
    );
    assert_eq!(
        setup_done(
            &[
                stopping(connected(42, ALICE), EndedBy::Request, at),
                asked(43, Some(42))
            ],
            &setups,
            &outcome(43, None)
        ),
        SetupDone::Connected { stop: None }
    );
}

#[test]
fn settings_applied_for_a_replacement_no_longer_waiting_stop_the_session_it_replaces() {
    let at = Instant::now();
    let setups = [setup(43, Some(42))];
    for sessions in [
        vec![connected(42, ALICE)],
        vec![
            connected(42, ALICE),
            stopping(asked(43, Some(42)), EndedBy::Request, at),
        ],
    ] {
        assert_eq!(
            setup_done(&sessions, &setups, &outcome(43, None)),
            SetupDone::NotWaiting {
                stop: Some(SessionId(42))
            }
        );
    }
}

#[test]
fn settings_that_were_not_applied_leave_the_session_replaced_up() {
    let at = Instant::now();
    assert_eq!(
        setup_done(
            &[
                connected(42, ALICE),
                stopping(asked(43, Some(42)), EndedBy::Request, at)
            ],
            &[setup(43, Some(42))],
            &outcome(43, Some(TunnelSetupStep::TunnelRoutes))
        ),
        SetupDone::NotWaiting { stop: None }
    );
}

#[test]
fn an_outcome_no_session_waits_for_is_not_taken() {
    let at = Instant::now();
    for (sessions, setups) in [
        (vec![], vec![]),
        (
            vec![stopping(asked(43, None), EndedBy::Request, at)],
            vec![setup(43, None)],
        ),
    ] {
        assert_eq!(
            setup_done(&sessions, &setups, &outcome(43, None)),
            SetupDone::NotWaiting { stop: None }
        );
    }
}

#[test]
fn a_session_ended_unasked_and_without_a_problem_was_ended_by_openconnect() {
    let facts = end_facts(&connected(42, ALICE), Some(-32));
    assert_eq!(facts.ended_by, EndedBy::OpenConnect);
    assert_eq!(facts.stage, SessionStage::Connected);
    assert_eq!(facts.code, Some(-32));
    assert!(!facts.detached);
}

#[test]
fn a_session_the_helper_refused_or_stopped_was_ended_by_the_helper() {
    let at = Instant::now();
    let mut rejected = session(43, ALICE);
    rejected.facts.rejected_certificate = Some(PIN.to_owned());
    let mut asked_again = session(43, ALICE);
    asked_again.facts.asked_again = Some(Credential::Otp);
    let mut failed = asked(43, None);
    failed.facts.setup_failure = Some(TunnelSetupStep::TunnelRoutes);
    let failed = stopping(failed, EndedBy::Helper, at);
    for session in [rejected, asked_again, failed] {
        let facts = end_facts(&session, Some(1));
        assert_eq!(facts.ended_by, EndedBy::Helper);
        assert_eq!(connect_end(&session), Some(ConnectEnd::Failed));
    }
}

#[test]
fn a_session_asked_to_stop_was_ended_by_the_request_and_its_connection_cancelled() {
    let at = Instant::now();
    let mut cancelled = stopping(session(43, ALICE), EndedBy::Request, at);
    cancelled.facts.rejected_certificate = Some(PIN.to_owned());
    assert_eq!(end_facts(&cancelled, Some(-4)).ended_by, EndedBy::Request);
    assert_eq!(connect_end(&cancelled), Some(ConnectEnd::Cancelled));
    let disconnected = stopping(connected(42, ALICE), EndedBy::Request, at);
    assert_eq!(connect_end(&disconnected), None);
}

#[test]
fn a_session_left_running_has_no_code() {
    let at = Instant::now();
    let facts = end_facts(&stopping(connected(42, ALICE), EndedBy::Request, at), None);
    assert!(facts.detached);
    assert_eq!(facts.code, None);
}

#[test]
fn a_session_asked_to_stop_is_left_running_10_seconds_later() {
    let at = Instant::now();
    let sessions = [
        stopping(connected(42, ALICE), EndedBy::Request, stop_deadline(at)),
        session(43, ALICE),
    ];
    assert_eq!(next_deadline(&sessions), Some(at + Duration::from_secs(10)));
    assert_eq!(overdue(&sessions, at + Duration::from_millis(9_999)), []);
    assert_eq!(
        overdue(&sessions, at + Duration::from_secs(10)),
        [SessionId(42)]
    );
    assert_eq!(next_deadline(&[session(43, ALICE)]), None);
}
