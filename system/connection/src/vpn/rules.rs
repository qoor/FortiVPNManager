use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fvm_common_base::protocol::{
    ConnectEnd, ConnectedTunnel, EndedBy, ListedSession, RefusalReason, RequestValue,
    SessionEndFacts, SessionId, SessionSettings, SessionStage, SessionState, VpnRefusal,
};
use fvm_common_base::validation::{InvalidValue, check_otp, check_session_settings};
use fvm_system_protocol::service::{AppId, TunnelSetupOutcome};

use super::{Otp, Session, Setup};

/// How long a session asked to stop may take to end before it is left running without logging out.
const STOP_TIMEOUT: Duration = Duration::from_secs(10);
/// The seconds from the start of 1970 to the start of 2026, in UTC.
const SECONDS_TO_2026: u64 = 1_767_225_600;

/// A refused request: the answer to the app, and why in English for the logs.
pub(super) struct Refused {
    pub(super) answer: VpnRefusal,
    pub(super) why: String,
}

/// Whether a connect request is taken: its values are valid and the Helper has no active session.
pub(super) fn connect(sessions: &[Session], settings: &SessionSettings) -> Result<(), Refused> {
    check_session_settings(settings).map_err(invalid)?;
    if let Some(active) = sessions.first() {
        return Err(refused(
            RefusalReason::OtherSession,
            format!("session {} is active", active.id),
        ));
    }
    Ok(())
}

/// Whether a refresh request is taken: its values are valid, the Helper holds no session other
/// than the one it replaces, and that one is a connected session of the user that is not stopping.
pub(super) fn refresh(
    sessions: &[Session],
    user: u32,
    replacing: SessionId,
    settings: &SessionSettings,
) -> Result<(), Refused> {
    check_session_settings(settings).map_err(invalid)?;
    let replaced = active(sessions, user, replacing)?;
    if let Some(other) = sessions.iter().find(|session| session.id != replacing) {
        return Err(refused(
            RefusalReason::OtherSession,
            format!("session {} is active", other.id),
        ));
    }
    if replaced.tunnel.is_none() || replaced.stop.is_some() {
        return Err(refused(
            RefusalReason::SessionUnavailable,
            format!("session {replacing} is not connected, or is stopping"),
        ));
    }
    Ok(())
}

/// What a disconnect request asks of an active session of the user.
#[derive(PartialEq, Debug)]
pub(super) enum Disconnect {
    Stop,
    /// The session was asked to stop before.
    AlreadyStopping,
}

pub(super) fn disconnect(
    sessions: &[Session],
    user: u32,
    session: SessionId,
) -> Result<Disconnect, Refused> {
    let found = active(sessions, user, session)?;
    Ok(if found.stop.is_some() {
        Disconnect::AlreadyStopping
    } else {
        Disconnect::Stop
    })
}

/// Whether an OTP is taken: it is valid, and it is for an active session of the user that waits
/// for one.
pub(super) fn submit_otp(
    sessions: &[Session],
    user: u32,
    session: SessionId,
    otp: &str,
) -> Result<(), Refused> {
    check_otp(otp).map_err(invalid)?;
    let found = active(sessions, user, session)?;
    if found.otp != Otp::Waiting || found.stop.is_some() {
        return Err(refused(
            RefusalReason::SessionUnavailable,
            format!("session {session} is not waiting for an OTP"),
        ));
    }
    Ok(())
}

/// The sessions of `user` that are not stopping yet.
pub(super) fn user_sessions_to_stop(sessions: &[Session], user: u32) -> Vec<SessionId> {
    to_stop(sessions, |session| session.user == user)
}

/// The sessions `app` asked for that are being connected and not stopping yet.
pub(super) fn connections_to_cancel(sessions: &[Session], app: AppId) -> Vec<SessionId> {
    to_stop(sessions, |session| {
        session.app == app && session.tunnel.is_none()
    })
}

/// The sessions that are not stopping yet.
pub(super) fn all_to_stop(sessions: &[Session]) -> Vec<SessionId> {
    to_stop(sessions, |_| true)
}

/// Whether a session that is not stopping yet can be stopped for a problem the Helper saw.
pub(super) fn stoppable(session: &Session) -> bool {
    session.stop.is_none()
}

/// The active sessions of `user`, as an app is told them.
pub(super) fn listed(sessions: &[Session], user: u32) -> Vec<ListedSession> {
    sessions
        .iter()
        .filter(|session| session.user == user)
        .map(|session| ListedSession {
            session: session.id,
            state: if session.stop.is_some() {
                SessionState::Stopping
            } else if session.tunnel.is_some() {
                SessionState::Connected
            } else {
                SessionState::Connecting
            },
            tunnel: session.tunnel,
        })
        .collect()
}

/// The number of a new session: the tenths of a second from the start of 2026 to `now`, or one
/// past the last session's when that is not larger.
pub(super) fn next_id(last: Option<SessionId>, now: SystemTime) -> SessionId {
    let since_2026 = now
        .duration_since(UNIX_EPOCH + Duration::from_secs(SECONDS_TO_2026))
        .unwrap_or_default();
    let from_clock = u64::try_from(since_2026.as_millis() / 100).expect("the tenths fit in u64");
    match last {
        Some(SessionId(last)) if from_clock <= last => SessionId(last + 1),
        _ => SessionId(from_clock),
    }
}

/// Whether `session` is held and not connected yet.
pub(super) fn connecting(sessions: &[Session], session: SessionId) -> bool {
    sessions
        .iter()
        .any(|held| held.id == session && held.tunnel.is_none())
}

/// Whether `stage` is further than the session got so far.
pub(super) fn advanced(session: &Session, stage: SessionStage) -> bool {
    stage > session.stage
}

/// Whether the tunnel settings the gateway gave a session are to be applied: only while it is not
/// stopping.
pub(super) fn settings_wanted(session: &Session) -> bool {
    session.stop.is_none()
}

/// What came of applying a session's tunnel settings means for it, and for the session it
/// replaces.
#[derive(PartialEq, Debug)]
pub(super) enum SetupDone {
    /// No session waits for the outcome; the session replaced, when one is to be stopped now.
    NotWaiting {
        stop: Option<SessionId>,
    },
    /// The session is connected; the session it replaces, when one is to be stopped now.
    Connected {
        stop: Option<SessionId>,
    },
    Failed,
}

pub(super) fn setup_done(
    sessions: &[Session],
    setups: &[Setup],
    outcome: &TunnelSetupOutcome,
) -> SetupDone {
    let replaced = setups
        .iter()
        .find(|setup| setup.session == outcome.session)
        .and_then(|setup| setup.replacing)
        .filter(|replaced| {
            sessions
                .iter()
                .any(|held| held.id == *replaced && held.stop.is_none())
        });
    let waiting = sessions.iter().any(|session| {
        session.id == outcome.session && session.tunnel.is_none() && session.stop.is_none()
    });
    match (waiting, outcome.failure.is_some()) {
        (true, false) => SetupDone::Connected { stop: replaced },
        (true, true) => SetupDone::Failed,
        (false, false) => SetupDone::NotWaiting { stop: replaced },
        (false, true) => SetupDone::NotWaiting { stop: None },
    }
}

/// The tunnel of a session whose settings were applied at `now`.
pub(super) fn connected_tunnel(session: &Session, now: SystemTime) -> Option<ConnectedTunnel> {
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    session.tunnel_address.map(|address| ConnectedTunnel {
        address,
        since: u64::try_from(since.as_millis()).expect("the time fits in milliseconds"),
    })
}

/// What the Helper saw of how `session` ended: with the code openconnect ended it with, or none
/// when it was left running.
pub(super) fn end_facts(session: &Session, code: Option<i32>) -> SessionEndFacts {
    let facts = &session.facts;
    let problem = facts.asked_again.is_some()
        || facts.rejected_certificate.is_some()
        || facts.device_failed
        || facts.tunnel_problem.is_some()
        || facts.setup_failure.is_some();
    let ended_by = match &session.stop {
        Some(stop) => stop.by,
        None if problem => EndedBy::Helper,
        None => EndedBy::OpenConnect,
    };
    SessionEndFacts {
        stage: session.stage,
        ended_by,
        asked_again: facts.asked_again,
        rejected_certificate: facts.rejected_certificate.clone(),
        device_failed: facts.device_failed,
        tunnel_problem: facts.tunnel_problem,
        setup_failure: facts.setup_failure,
        detached: code.is_none(),
        code,
    }
}

/// How a connection ends that ended before it connected: cancelled when an app or the OS asked for
/// it to stop, failed otherwise.
pub(super) fn connect_end(session: &Session) -> Option<ConnectEnd> {
    if session.tunnel.is_some() {
        return None;
    }
    Some(match &session.stop {
        Some(stop) if stop.by == EndedBy::Request => ConnectEnd::Cancelled,
        _ => ConnectEnd::Failed,
    })
}

/// When a session asked to stop at `now` is left running.
pub(super) fn stop_deadline(now: Instant) -> Instant {
    now + STOP_TIMEOUT
}

/// The sessions asked to stop that did not end by `now`.
pub(super) fn overdue(sessions: &[Session], now: Instant) -> Vec<SessionId> {
    sessions
        .iter()
        .filter(|session| {
            session
                .stop
                .as_ref()
                .is_some_and(|stop| stop.deadline <= now)
        })
        .map(|session| session.id)
        .collect()
}

/// The earliest time a session asked to stop is left running.
pub(super) fn next_deadline(sessions: &[Session]) -> Option<Instant> {
    sessions
        .iter()
        .filter_map(|session| session.stop.as_ref().map(|stop| stop.deadline))
        .min()
}

fn to_stop(sessions: &[Session], chosen: impl Fn(&Session) -> bool) -> Vec<SessionId> {
    sessions
        .iter()
        .filter(|session| session.stop.is_none() && chosen(session))
        .map(|session| session.id)
        .collect()
}

fn active(sessions: &[Session], user: u32, session: SessionId) -> Result<&Session, Refused> {
    sessions
        .iter()
        .find(|held| held.id == session && held.user == user)
        .ok_or_else(|| {
            refused(
                RefusalReason::SessionUnavailable,
                format!("session {session} is not an active session of the user"),
            )
        })
}

fn refused(reason: RefusalReason, why: String) -> Refused {
    Refused {
        answer: VpnRefusal {
            reason,
            value: None,
            index: None,
        },
        why,
    }
}

fn invalid(value: InvalidValue) -> Refused {
    let name = match value.value {
        RequestValue::Host => "host",
        RequestValue::Port => "port",
        RequestValue::Realm => "realm",
        RequestValue::Username => "username",
        RequestValue::Password => "password",
        RequestValue::Certificate => "certificate",
        RequestValue::Otp => "OTP",
    };
    let place = value
        .index
        .map_or_else(String::new, |index| format!(" {index}"));
    Refused {
        answer: VpnRefusal {
            reason: RefusalReason::InvalidValue,
            value: Some(value.value),
            index: value.index,
        },
        why: format!("the {name}{place} {}", value.problem),
    }
}

#[cfg(test)]
mod tests;
