use std::net::Ipv4Addr;
use std::sync::mpsc::Sender;

use fvm_common_base::protocol::{
    AppRequest, AppResponse, ExceptionRouteStateChange, Ipv4Network, LogLine, SessionId,
};
use serde::de::IgnoredAny;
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
    /// The gateway the system's traffic goes by was kept, changed or lost, against the one it went
    /// by when a session's tunnel settings were applied.
    TunnelRouteStateChanged(TunnelRouteState),
    /// The network the device is on, or the targets whose exception routes could not be added,
    /// changed.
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

/// The session that ended.
pub struct SessionEnd {
    pub session: SessionId,
}

/// The tunnel settings the gateway gave a session.
pub struct TunnelSetup {
    pub session: SessionId,
    /// The name the OS gives the session's tunnel device.
    pub device: String,
    /// The VPN server's address.
    pub server: Ipv4Addr,
    /// The device's address in the tunnel.
    pub address: Ipv4Addr,
    /// How many bits of `address` name the tunnel's own network.
    pub prefix_length: u8,
    pub mtu: u32,
    /// The networks that go through the tunnel.
    pub routes: Vec<Ipv4Network>,
    /// Networks among `routes` that go around the tunnel.
    pub excluded: Vec<Ipv4Network>,
    pub dns: TunnelDns,
}

/// The DNS settings the gateway gave a tunnel. With no servers the system's DNS settings stay as
/// they are.
pub struct TunnelDns {
    pub servers: Vec<Ipv4Addr>,
    /// The domains a short name is tried in.
    pub domains: Vec<String>,
    /// The other domains whose names the servers answer.
    pub split_domains: Vec<String>,
}

/// Whether a session's tunnel settings were applied, and the step that failed.
pub struct TunnelSetupOutcome {
    pub session: SessionId,
    /// None when the settings were applied.
    pub failure: Option<TunnelSetupFailure>,
}

/// The step of applying tunnel settings that failed, with why.
pub struct TunnelSetupFailure {
    pub step: TunnelSetupStep,
    pub error: String,
}

/// A step of applying tunnel settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TunnelSetupStep {
    /// Reading the network the device is on.
    Network,
    /// Giving the tunnel device its address and MTU.
    Device,
    /// Adding the routes that go around the tunnel.
    ExceptionRoutes,
    /// Adding the routes that go through the tunnel.
    TunnelRoutes,
    Dns,
}

/// What it takes to undo the tunnel settings applied for a session. The routes and the address on
/// the tunnel device go with the device.
#[derive(Serialize, Deserialize)]
pub struct TunnelSettingsRecord {
    pub session: SessionId,
    /// Where the session's DNS settings were written, when it wrote some: the network service on
    /// macOS, the tunnel device on Windows.
    pub dns: Option<String>,
}

/// The exception routes the Helper has put in the system: the ones the users' exception rules ask
/// for and the ones the gateway excluded from a tunnel. A route that cannot be read is left out,
/// and the others are read.
#[derive(Default, Serialize, Deserialize)]
#[serde(from = "WrittenExceptionRoutes")]
pub struct ExceptionRoutesRecord {
    pub routes: Vec<ExceptionRoute>,
    /// How many routes the record had that could not be read.
    #[serde(skip)]
    pub unreadable: usize,
}

/// A route that sends a network around the tunnel, through the router of the network the device
/// is on.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ExceptionRoute {
    pub destination: Ipv4Network,
    pub router: Ipv4Addr,
    /// The name the OS gives the device the router is reached by.
    pub device: String,
}

/// The record of the exception routes as it is written, each route still to be read on its own.
#[derive(Deserialize)]
struct WrittenExceptionRoutes {
    #[serde(default)]
    routes: Vec<WrittenExceptionRoute>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WrittenExceptionRoute {
    Read(ExceptionRoute),
    Unreadable(IgnoredAny),
}

impl From<WrittenExceptionRoutes> for ExceptionRoutesRecord {
    fn from(written: WrittenExceptionRoutes) -> Self {
        let mut record = Self::default();
        for route in written.routes {
            match route {
                WrittenExceptionRoute::Read(route) => record.routes.push(route),
                WrittenExceptionRoute::Unreadable(_) => record.unreadable += 1,
            }
        }
        record
    }
}

/// Whether the system's traffic still goes by the gateway a session's tunnel was set up on.
pub struct TunnelRouteState {
    pub session: SessionId,
    pub route: TunnelRoute,
}

/// Where the system's traffic goes, measured against the gateway a tunnel was set up on: the
/// router of the network the device was on, and the device that reaches it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TunnelRoute {
    /// By that gateway.
    Kept,
    /// By another gateway.
    Changed,
    /// Nowhere: the device is on no network.
    Lost,
}

/// Where the device is and which targets of the exception rules could not be given a route.
pub struct ExceptionRouteState(pub ExceptionRouteStateChange);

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
