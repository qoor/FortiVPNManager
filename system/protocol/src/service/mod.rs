use std::sync::mpsc::Sender;

use fvm_common_base::protocol::{AppRequest, AppResponse, LogLine, SessionId};
use serde::{Deserialize, Serialize};

/// One request to the main service, with everything it takes to act on it.
pub enum ServiceMessage {
    /// A request an app sent.
    AppRequested(Requester, AppRequest),
    /// An app's connection closed.
    AppDisconnected(AppId),
    /// The answer to an app's request.
    Replied(Requester, AppResponse),
    /// A line about a session was recorded.
    LogRecorded(LogLine),
    /// A connection reached its next stage.
    ConnectProgressed(ConnectProgress),
    /// A connection ended as up, failed or cancelled.
    ConnectFinished(ConnectOutcome),
    /// A replacement ended as done, failed or cancelled.
    RefreshFinished(RefreshOutcome),
    /// A session is logged in, with what a later Helper needs to end it.
    SessionOpened(SessionRecord),
    /// A session ended.
    SessionEnded(SessionEnd),
    /// A session's tunnel settings are to be applied to the system.
    TunnelSetupRequested(TunnelSetup),
    /// A session's tunnel settings were applied, or could not be.
    TunnelSetupDone(TunnelSetupOutcome),
    /// Tunnel settings are about to be applied to the system, with what it takes to undo them.
    TunnelSettingsApplied(TunnelSettingsRecord),
    /// Tunnel settings were undone.
    TunnelSettingsReverted(TunnelSettingsRecord),
    /// The exception routes in the system change; it carries all that are in place or about
    /// to be added.
    ExceptionRoutesChanged(ExceptionRoutesRecord),
    /// Traffic started or stopped going through a session's tunnel.
    TunnelRouteStateChanged(TunnelRouteState),
    /// Exception routes were applied, or could not be.
    ExceptionRouteStateChanged(ExceptionRouteState),
    /// An earlier Helper left a session on the server.
    LeftoverSessionFound(SessionRecord),
    /// A session an earlier Helper left was logged out.
    LeftoverSessionLoggedOut(SessionRecord),
    /// An earlier Helper left tunnel settings in the system.
    LeftoverTunnelSettingsFound(TunnelSettingsRecord),
    /// An earlier Helper left exception routes in the system.
    LeftoverExceptionRoutesFound(ExceptionRoutesRecord),
    /// Everything an earlier Helper left has been reported.
    LeftoverCheckFinished,
    /// The OS told the Helper service to stop.
    StopRequested,
}

impl From<LogLine> for ServiceMessage {
    fn from(line: LogLine) -> Self {
        Self::LogRecorded(line)
    }
}

/// What names one connected app in the Helper: the number of its connection, counted from the
/// first one the Helper took.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct AppId(pub u64);

/// Who sent a request.
pub struct Requester {
    pub app: AppId,
    /// The user the app runs as, as the OS names it on the connection.
    pub user: u32,
    /// The sequence number the app gave the request.
    pub sequence: u64,
}

/// The stage a connection reached.
pub struct ConnectProgress;

/// How a connection ended, with the tunnel address or the reason.
pub struct ConnectOutcome;

/// How a replacement ended, with the reason when it did not happen.
pub struct RefreshOutcome;

/// What a later Helper needs to log a session out of the server.
#[derive(Serialize, Deserialize)]
pub struct SessionRecord {
    pub session: SessionId,
}

/// The session that ended and why.
pub struct SessionEnd;

/// The tunnel settings the gateway gave a session.
pub struct TunnelSetup;

/// Whether a session's tunnel settings were applied, and the step that failed.
pub struct TunnelSetupOutcome;

/// What it takes to undo the tunnel settings applied for a session.
#[derive(Serialize, Deserialize)]
pub struct TunnelSettingsRecord {
    pub session: SessionId,
}

/// The exception routes the Helper has put in the system.
#[derive(Serialize, Deserialize)]
pub struct ExceptionRoutesRecord {}

/// Whether traffic for the VPN's networks goes through a session's tunnel.
pub struct TunnelRouteState;

/// Which exception routes are in place and which could not be added.
pub struct ExceptionRouteState;

/// Puts messages into the main service's queue.
pub struct ServiceClient {
    queue: Sender<ServiceMessage>,
}

impl ServiceClient {
    /// Creates a client of the main service's queue.
    #[must_use]
    pub fn new(queue: Sender<ServiceMessage>) -> Self {
        Self { queue }
    }

    /// Puts one message into the main service's queue.
    ///
    /// # Panics
    ///
    /// Panics if the main service's queue is gone.
    pub fn push(&self, message: ServiceMessage) {
        self.queue
            .send(message)
            .expect("the main service outlives its features");
    }
}

#[cfg(test)]
mod tests;
