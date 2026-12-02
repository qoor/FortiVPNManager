pub mod channel;
pub mod encoding;
pub mod frame;
pub mod negotiation;

use std::fmt;
use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

use self::encoding::DecodeError;

/// What names one VPN session to the app, the Helper and the logs: a number, written as ten digits.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub u64);

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:010}", self.0)
    }
}

/// The kinds of request, each with the number it has in a message. An answer has the kind of the
/// request it answers.
#[derive(Clone, Copy)]
#[repr(u8)]
pub enum RequestKind {
    Connect = 1,
    Refresh = 2,
    Disconnect = 3,
    SubmitOtp = 4,
    ListSessions = 5,
    ReadExceptionRules = 6,
    WriteExceptionRules = 7,
    PrepareUpdate = 8,
    InstallUpdate = 9,
    ReadPreparedUpdate = 10,
    DiscardPreparedUpdate = 11,
    Quit = 12,
}

impl RequestKind {
    /// The kind that has `number` in a message, when there is one.
    #[must_use]
    fn from_number(number: u8) -> Option<Self> {
        match number {
            1 => Some(Self::Connect),
            2 => Some(Self::Refresh),
            3 => Some(Self::Disconnect),
            4 => Some(Self::SubmitOtp),
            5 => Some(Self::ListSessions),
            6 => Some(Self::ReadExceptionRules),
            7 => Some(Self::WriteExceptionRules),
            8 => Some(Self::PrepareUpdate),
            9 => Some(Self::InstallUpdate),
            10 => Some(Self::ReadPreparedUpdate),
            11 => Some(Self::DiscardPreparedUpdate),
            12 => Some(Self::Quit),
            _ => None,
        }
    }

    /// The number the kind has in a message.
    #[must_use]
    fn number(self) -> u8 {
        self as u8
    }
}

/// One request an app sends to the Helper on the request channel.
#[derive(Serialize)]
#[serde(untagged)]
pub enum AppRequest {
    Connect(ConnectRequest),
    Refresh(RefreshRequest),
    Disconnect(DisconnectRequest),
    SubmitOtp(OtpSubmission),
    ListSessions(SessionListRequest),
    ReadExceptionRules(ExceptionRulesReadRequest),
    WriteExceptionRules(ExceptionRulesWriteRequest),
    PrepareUpdate(UpdatePrepareRequest),
    InstallUpdate(UpdateInstallRequest),
    ReadPreparedUpdate(PreparedUpdateReadRequest),
    DiscardPreparedUpdate(PreparedUpdateDiscardRequest),
    Quit(AppQuitRequest),
}

impl AppRequest {
    /// The kind of the request.
    #[must_use]
    pub fn kind(&self) -> RequestKind {
        match self {
            Self::Connect(_) => RequestKind::Connect,
            Self::Refresh(_) => RequestKind::Refresh,
            Self::Disconnect(_) => RequestKind::Disconnect,
            Self::SubmitOtp(_) => RequestKind::SubmitOtp,
            Self::ListSessions(_) => RequestKind::ListSessions,
            Self::ReadExceptionRules(_) => RequestKind::ReadExceptionRules,
            Self::WriteExceptionRules(_) => RequestKind::WriteExceptionRules,
            Self::PrepareUpdate(_) => RequestKind::PrepareUpdate,
            Self::InstallUpdate(_) => RequestKind::InstallUpdate,
            Self::ReadPreparedUpdate(_) => RequestKind::ReadPreparedUpdate,
            Self::DiscardPreparedUpdate(_) => RequestKind::DiscardPreparedUpdate,
            Self::Quit(_) => RequestKind::Quit,
        }
    }
}

/// Asks for a new session to be opened and its tunnel brought up.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectRequest {
    pub settings: SessionSettings,
}

/// Asks for a new session to be opened in place of one that is up.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshRequest {
    /// The session the new one takes the place of.
    pub replacing: SessionId,
    pub settings: SessionSettings,
}

/// What a new session is opened with: the gateway, the account and the gateway certificates to
/// trust.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSettings {
    /// The gateway's host name or IPv4 address.
    pub host: String,
    pub port: u16,
    /// The realm the gateway's URL path names; none when the gateway has none.
    pub realm: Option<String>,
    pub username: String,
    pub password: String,
    /// The gateway certificates to trust: `pin-sha256:` and the base64 of the SHA-256 hash of a
    /// certificate's public key.
    pub certificates: Vec<String>,
    pub dtls: bool,
}

/// Asks for one session to be ended.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisconnectRequest {
    pub session: SessionId,
}

/// The OTP for a session that is waiting for one.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OtpSubmission {
    pub session: SessionId,
    pub otp: String,
}

/// Asks which sessions the user has in the Helper.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionListRequest {}

/// Asks for the user's exception rules and the state of their routes.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExceptionRulesReadRequest {}

/// The user's exception rules, to replace the ones the Helper holds.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExceptionRulesWriteRequest {
    /// The networks the rules apply on: they are used while the device's address is in one.
    pub networks: Vec<Ipv4Network>,
    /// The hosts and networks that go around the VPN, through the router of the network the
    /// device is on.
    pub targets: Vec<Ipv4Network>,
}

/// Asks for a downloaded installer to be made ready to install.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdatePrepareRequest {
    /// The path of the installer, named `FortiVPNManager-<version>` with the extension of the OS's
    /// installers.
    pub installer: String,
    /// The path of the file that lists the SHA-256 hashes of the release's files.
    pub checksums: String,
    /// The path of the Ed25519 signature of the checksum file.
    pub signature: String,
}

/// Asks for the prepared update to be installed.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateInstallRequest {
    /// The number that names the records of this installation.
    pub install: u64,
}

/// Asks which update is prepared.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedUpdateReadRequest {}

/// Asks for the prepared update to be deleted.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedUpdateDiscardRequest {}

/// Tells the Helper that the app is quitting.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppQuitRequest {}

/// The Helper's answer to one request, on the request channel. Each kind of request has its own
/// answer.
#[derive(Serialize)]
#[serde(untagged)]
pub enum AppResponse {
    Connect(ConnectResponse),
    Refresh(RefreshResponse),
    Disconnect(DisconnectResponse),
    SubmitOtp(OtpSubmissionResponse),
    ListSessions(SessionListResponse),
    ReadExceptionRules(ExceptionRulesReadResponse),
    WriteExceptionRules(ExceptionRulesWriteResponse),
    PrepareUpdate(UpdatePrepareResponse),
    InstallUpdate(UpdateInstallResponse),
    ReadPreparedUpdate(PreparedUpdateReadResponse),
    DiscardPreparedUpdate(PreparedUpdateDiscardResponse),
    Quit(AppQuitResponse),
}

impl AppResponse {
    /// The kind of the request the answer is to.
    #[must_use]
    pub fn kind(&self) -> RequestKind {
        match self {
            Self::Connect(_) => RequestKind::Connect,
            Self::Refresh(_) => RequestKind::Refresh,
            Self::Disconnect(_) => RequestKind::Disconnect,
            Self::SubmitOtp(_) => RequestKind::SubmitOtp,
            Self::ListSessions(_) => RequestKind::ListSessions,
            Self::ReadExceptionRules(_) => RequestKind::ReadExceptionRules,
            Self::WriteExceptionRules(_) => RequestKind::WriteExceptionRules,
            Self::PrepareUpdate(_) => RequestKind::PrepareUpdate,
            Self::InstallUpdate(_) => RequestKind::InstallUpdate,
            Self::ReadPreparedUpdate(_) => RequestKind::ReadPreparedUpdate,
            Self::DiscardPreparedUpdate(_) => RequestKind::DiscardPreparedUpdate,
            Self::Quit(_) => RequestKind::Quit,
        }
    }
}

/// The Helper's answer to a request for a new session.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectResponse {
    /// The new session; none when the request was refused.
    pub session: Option<SessionId>,
    pub refusal: Option<VpnRefusal>,
}

/// The Helper's answer to a request for a session in place of one that is up.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshResponse {
    /// The new session; none when the request was refused.
    pub session: Option<SessionId>,
    pub refusal: Option<VpnRefusal>,
}

/// The Helper's answer to a request for a session to be ended.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisconnectResponse {
    /// Why the request was refused; none when the Helper took it.
    pub refusal: Option<VpnRefusal>,
}

/// The Helper's answer to an OTP.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OtpSubmissionResponse {
    /// Why the OTP was refused; none when the Helper took it.
    pub refusal: Option<VpnRefusal>,
}

/// The Helper's answer with the sessions the user has.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionListResponse {
    pub sessions: Vec<ListedSession>,
}

/// Why the Helper refused a request about a VPN session.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VpnRefusal {
    pub reason: RefusalReason,
    /// The value that is not valid, when that is the reason.
    pub value: Option<RequestValue>,
    /// The entry's place in its list, counted from 0, when the value is an entry of a list.
    pub index: Option<usize>,
}

/// Why the Helper refused a request about a VPN session, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum RefusalReason {
    /// A value of the request is not valid.
    InvalidValue = 1,
    /// The Helper has another session, of any user.
    OtherSession = 2,
    /// The session the request names cannot take it: it is not an active session of the user,
    /// or it is not in the state the request needs.
    SessionUnavailable = 3,
}

impl From<RefusalReason> for u8 {
    fn from(reason: RefusalReason) -> Self {
        reason as Self
    }
}

impl TryFrom<u8> for RefusalReason {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::InvalidValue),
            2 => Ok(Self::OtherSession),
            3 => Ok(Self::SessionUnavailable),
            _ => Err(DecodeError),
        }
    }
}

/// A value of a request about a VPN session, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum RequestValue {
    Host = 1,
    Port = 2,
    Realm = 3,
    Username = 4,
    Password = 5,
    Certificate = 6,
    Otp = 7,
}

impl From<RequestValue> for u8 {
    fn from(value: RequestValue) -> Self {
        value as Self
    }
}

impl TryFrom<u8> for RequestValue {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::Host),
            2 => Ok(Self::Port),
            3 => Ok(Self::Realm),
            4 => Ok(Self::Username),
            5 => Ok(Self::Password),
            6 => Ok(Self::Certificate),
            7 => Ok(Self::Otp),
            _ => Err(DecodeError),
        }
    }
}

/// One active session of the user, as the Helper holds it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListedSession {
    pub session: SessionId,
    pub state: SessionState,
    /// The session's tunnel, while it is connected.
    pub tunnel: Option<ConnectedTunnel>,
}

/// Where an active session is, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum SessionState {
    Connecting = 1,
    Connected = 2,
    /// Asked to stop, and not ended yet.
    Stopping = 3,
}

impl From<SessionState> for u8 {
    fn from(state: SessionState) -> Self {
        state as Self
    }
}

impl TryFrom<u8> for SessionState {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::Connecting),
            2 => Ok(Self::Connected),
            3 => Ok(Self::Stopping),
            _ => Err(DecodeError),
        }
    }
}

/// The tunnel of a connected session.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectedTunnel {
    /// The device's address in the tunnel.
    pub address: Ipv4Addr,
    /// When the tunnel's settings were applied, in milliseconds since the start of 1970.
    pub since: u64,
}

/// The Helper's answer with the user's exception rules and the state of their routes.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExceptionRulesReadResponse {
    pub networks: Vec<Ipv4Network>,
    pub targets: Vec<Ipv4Network>,
    pub state: ExceptionRouteStateChange,
}

/// The Helper's answer to the user's exception rules.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExceptionRulesWriteResponse {
    /// Why the rules were refused; none when the Helper took them.
    pub refusal: Option<RuleRefusal>,
}

/// The entry of the exception rules that made the Helper refuse them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleRefusal {
    pub list: RuleList,
    /// The entry's place in its list, counted from 0.
    pub index: usize,
    pub problem: RuleProblem,
}

/// A list of the exception rules, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum RuleList {
    Networks = 1,
    Targets = 2,
}

impl From<RuleList> for u8 {
    fn from(list: RuleList) -> Self {
        list as Self
    }
}

impl TryFrom<u8> for RuleList {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::Networks),
            2 => Ok(Self::Targets),
            _ => Err(DecodeError),
        }
    }
}

/// What is wrong with an entry of the exception rules, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum RuleProblem {
    /// The list already holds as many entries as it may.
    TooMany = 1,
    /// The prefix is shorter than the rules allow.
    PrefixTooShort = 2,
    /// No route can go to the address: it is in `0.0.0.0/8` or `127.0.0.0/8`, or from
    /// `224.0.0.0` up.
    Unroutable = 3,
    /// Bits are set after the prefix.
    HostBitsSet = 4,
    /// The entry shares addresses with an earlier entry of its list.
    Overlapping = 5,
}

impl From<RuleProblem> for u8 {
    fn from(problem: RuleProblem) -> Self {
        problem as Self
    }
}

impl TryFrom<u8> for RuleProblem {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::TooMany),
            2 => Ok(Self::PrefixTooShort),
            3 => Ok(Self::Unroutable),
            4 => Ok(Self::HostBitsSet),
            5 => Ok(Self::Overlapping),
            _ => Err(DecodeError),
        }
    }
}

/// The Helper's answer to a request for an installer to be made ready.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdatePrepareResponse {
    /// The version now prepared; none when the request was refused.
    pub version: Option<Version>,
    pub refusal: Option<UpdateRefusal>,
}

/// The Helper's answer to a request for the prepared update to be installed.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateInstallResponse {
    /// The process number of the OS's installer program, when the Helper runs it directly; none
    /// when the request was refused.
    pub installer: Option<u32>,
    pub refusal: Option<UpdateRefusal>,
}

/// The Helper's answer with the update that is prepared.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedUpdateReadResponse {
    /// The version prepared; none when no update is prepared.
    pub version: Option<Version>,
}

/// The Helper's answer to a request for the prepared update to be deleted.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedUpdateDiscardResponse {
    /// Why the request was refused; none when the Helper took it.
    pub refusal: Option<UpdateRefusal>,
}

/// A version of the product: three numbers, written as `26.2.0`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// The version `text` writes, when it is three numbers joined by dots, each without leading
    /// zeros.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let number = |part: &str| {
            let plain = !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'));
            if plain { part.parse().ok() } else { None }
        };
        let mut parts = text.split('.');
        let version = Self {
            major: number(parts.next()?)?,
            minor: number(parts.next()?)?,
            patch: number(parts.next()?)?,
        };
        parts.next().is_none().then_some(version)
    }
}

/// `26.2.0`.
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl TryFrom<String> for Version {
    type Error = DecodeError;

    fn try_from(text: String) -> Result<Self, DecodeError> {
        Self::parse(&text).ok_or(DecodeError)
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.to_string()
    }
}

/// Why the Helper refused a request about an update.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateRefusal {
    pub reason: UpdateRefusalReason,
    /// The file of the request the reason is about, when it is about one.
    pub file: Option<UpdateFile>,
}

/// Why the Helper refused a request about an update, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum UpdateRefusalReason {
    /// A path of the request is not valid.
    InvalidValue = 1,
    /// A file of the request cannot be read, or is not a regular file.
    Unreadable = 2,
    /// The signature does not match the checksum file.
    SignatureInvalid = 3,
    /// The checksum file does not list the installer once with the installer's hash.
    ChecksumMismatch = 4,
    /// The update is not newer than the running version.
    VersionNotNewer = 5,
    /// An installer program is running.
    Installing = 6,
    /// No update is prepared.
    NothingPrepared = 7,
    /// The Helper could not write, delete or run what the request needs.
    HelperFailed = 8,
    /// The app's earlier request to prepare or install an update has not been answered yet.
    RequestPending = 9,
}

impl From<UpdateRefusalReason> for u8 {
    fn from(reason: UpdateRefusalReason) -> Self {
        reason as Self
    }
}

impl TryFrom<u8> for UpdateRefusalReason {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::InvalidValue),
            2 => Ok(Self::Unreadable),
            3 => Ok(Self::SignatureInvalid),
            4 => Ok(Self::ChecksumMismatch),
            5 => Ok(Self::VersionNotNewer),
            6 => Ok(Self::Installing),
            7 => Ok(Self::NothingPrepared),
            8 => Ok(Self::HelperFailed),
            9 => Ok(Self::RequestPending),
            _ => Err(DecodeError),
        }
    }
}

/// A file of a request to prepare an update, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum UpdateFile {
    Installer = 1,
    Checksums = 2,
    Signature = 3,
}

impl From<UpdateFile> for u8 {
    fn from(file: UpdateFile) -> Self {
        file as Self
    }
}

impl TryFrom<u8> for UpdateFile {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::Installer),
            2 => Ok(Self::Checksums),
            3 => Ok(Self::Signature),
            _ => Err(DecodeError),
        }
    }
}

/// The Helper's answer to an app that is quitting.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppQuitResponse {}

/// A change of a state the Helper manages, on the propagation channel.
#[derive(Serialize)]
#[serde(untagged)]
pub enum StateChange {
    Vpn(VpnStateChange),
    ExceptionRoute(ExceptionRouteStateChange),
    HelperStopping(HelperStopping),
}

/// A change of a VPN session's state.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "WrittenVpnStateChange", into = "WrittenVpnStateChange")]
pub struct VpnStateChange {
    pub session: SessionId,
    pub change: VpnChange,
}

/// What changed of a VPN session.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum VpnChange {
    /// A connection reached a stage.
    Progressed(SessionStage),
    /// A connection asked for with a connect request ended.
    Connected(ConnectResult),
    /// A connection asked for with a refresh request ended; `replaced` is the session it was to
    /// take the place of.
    Refreshed {
        replaced: SessionId,
        result: ConnectResult,
    },
    /// The session ended.
    Ended(SessionEndFacts),
    /// The system's traffic was found to go by the gateway the session's tunnel was set up on, by
    /// another, or by none.
    RouteChanged(TunnelRoute),
}

/// A VPN state change as a message holds it: the kind of the change and the values of that kind.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenVpnStateChange {
    session: SessionId,
    kind: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stage: Option<SessionStage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<ConnectResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaced: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<SessionEndFacts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    route: Option<TunnelRoute>,
}

const PROGRESSED: u8 = 1;
const CONNECTED: u8 = 2;
const REFRESHED: u8 = 3;
const ENDED: u8 = 4;
const ROUTE_CHANGED: u8 = 5;

impl From<VpnStateChange> for WrittenVpnStateChange {
    fn from(change: VpnStateChange) -> Self {
        let mut written = Self {
            session: change.session,
            kind: 0,
            stage: None,
            result: None,
            replaced: None,
            end: None,
            route: None,
        };
        match change.change {
            VpnChange::Progressed(stage) => {
                written.kind = PROGRESSED;
                written.stage = Some(stage);
            }
            VpnChange::Connected(result) => {
                written.kind = CONNECTED;
                written.result = Some(result);
            }
            VpnChange::Refreshed { replaced, result } => {
                written.kind = REFRESHED;
                written.replaced = Some(replaced);
                written.result = Some(result);
            }
            VpnChange::Ended(facts) => {
                written.kind = ENDED;
                written.end = Some(facts);
            }
            VpnChange::RouteChanged(route) => {
                written.kind = ROUTE_CHANGED;
                written.route = Some(route);
            }
        }
        written
    }
}

impl TryFrom<WrittenVpnStateChange> for VpnStateChange {
    type Error = DecodeError;

    /// Takes the values the kind of the change needs, and refuses a change that holds a value of
    /// another kind.
    fn try_from(written: WrittenVpnStateChange) -> Result<Self, DecodeError> {
        let WrittenVpnStateChange {
            session,
            kind,
            mut stage,
            mut result,
            mut replaced,
            mut end,
            mut route,
        } = written;
        let change = match kind {
            PROGRESSED => VpnChange::Progressed(stage.take().ok_or(DecodeError)?),
            CONNECTED => VpnChange::Connected(result.take().ok_or(DecodeError)?),
            REFRESHED => VpnChange::Refreshed {
                replaced: replaced.take().ok_or(DecodeError)?,
                result: result.take().ok_or(DecodeError)?,
            },
            ENDED => VpnChange::Ended(end.take().ok_or(DecodeError)?),
            ROUTE_CHANGED => VpnChange::RouteChanged(route.take().ok_or(DecodeError)?),
            _ => return Err(DecodeError),
        };
        if stage.is_some()
            || result.is_some()
            || replaced.is_some()
            || end.is_some()
            || route.is_some()
        {
            return Err(DecodeError);
        }
        Ok(Self { session, change })
    }
}

/// How far a session got, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum SessionStage {
    Started = 0,
    /// The gateway's certificate was trusted.
    GatewayConnected = 1,
    OtpPrompted = 2,
    /// The login succeeded.
    Authenticated = 3,
    /// The tunnel settings were applied.
    Connected = 4,
}

impl From<SessionStage> for u8 {
    fn from(stage: SessionStage) -> Self {
        stage as Self
    }
}

impl TryFrom<u8> for SessionStage {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            0 => Ok(Self::Started),
            1 => Ok(Self::GatewayConnected),
            2 => Ok(Self::OtpPrompted),
            3 => Ok(Self::Authenticated),
            4 => Ok(Self::Connected),
            _ => Err(DecodeError),
        }
    }
}

/// Where the system's traffic goes, measured against the gateway a session's tunnel was set up
/// on: the router of the network the device was on, and the device that reaches it. It has a
/// number in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum TunnelRoute {
    /// By that gateway.
    Kept = 1,
    /// By another gateway.
    Changed = 2,
    /// Nowhere: the device is on no network.
    Lost = 3,
}

impl From<TunnelRoute> for u8 {
    fn from(route: TunnelRoute) -> Self {
        route as Self
    }
}

impl TryFrom<u8> for TunnelRoute {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::Kept),
            2 => Ok(Self::Changed),
            3 => Ok(Self::Lost),
            _ => Err(DecodeError),
        }
    }
}

/// How a connection ended: connected, with its tunnel, or not.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectResult {
    pub outcome: ConnectEnd,
    /// The tunnel, when the session connected.
    pub tunnel: Option<ConnectedTunnel>,
}

/// How a connection ended, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum ConnectEnd {
    Connected = 1,
    /// The session ended before it connected, without being asked to stop.
    Failed = 2,
    /// The session ended before it connected, after it was asked to stop.
    Cancelled = 3,
}

impl From<ConnectEnd> for u8 {
    fn from(outcome: ConnectEnd) -> Self {
        outcome as Self
    }
}

impl TryFrom<u8> for ConnectEnd {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::Connected),
            2 => Ok(Self::Failed),
            3 => Ok(Self::Cancelled),
            _ => Err(DecodeError),
        }
    }
}

/// What the Helper saw of how a session ended.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionEndFacts {
    /// How far the session got.
    pub stage: SessionStage,
    pub ended_by: EndedBy,
    /// The credentials the gateway asked for a second time.
    pub asked_again: Option<Credential>,
    /// The gateway certificate the session did not trust, as `pin-sha256:` and its base64.
    pub rejected_certificate: Option<String>,
    /// Whether the tunnel device could not be opened.
    pub device_failed: bool,
    /// What was wrong with the tunnel settings the gateway gave.
    pub tunnel_problem: Option<TunnelProblem>,
    /// The step of applying the tunnel settings that failed.
    pub setup_failure: Option<TunnelSetupStep>,
    /// Whether the session was left running because it did not end in time after it was asked
    /// to stop.
    pub detached: bool,
    /// The code `OpenConnect` ended the session with; none for a session left running.
    pub code: Option<i32>,
}

/// What ended a session, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum EndedBy {
    /// `OpenConnect` ended it for what it saw, unasked.
    OpenConnect = 1,
    /// An app or the OS asked for it to stop.
    Request = 2,
    /// The Helper refused or stopped it for what it saw.
    Helper = 3,
}

impl From<EndedBy> for u8 {
    fn from(ended_by: EndedBy) -> Self {
        ended_by as Self
    }
}

impl TryFrom<u8> for EndedBy {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::OpenConnect),
            2 => Ok(Self::Request),
            3 => Ok(Self::Helper),
            _ => Err(DecodeError),
        }
    }
}

/// What a gateway asks for at login, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum Credential {
    Password = 1,
    Otp = 2,
}

impl From<Credential> for u8 {
    fn from(credential: Credential) -> Self {
        credential as Self
    }
}

impl TryFrom<u8> for Credential {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::Password),
            2 => Ok(Self::Otp),
            _ => Err(DecodeError),
        }
    }
}

/// What is wrong with the tunnel settings a gateway gave, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum TunnelProblem {
    /// The device's address is missing or is not an IPv4 address.
    Address = 1,
    /// The netmask is not one.
    Netmask = 2,
    /// The MTU is outside 68 to 65535.
    Mtu = 3,
    /// A network that goes through or around the tunnel cannot be read.
    Network = 4,
    /// The tunnel would take all traffic.
    FullTunnel = 5,
    /// A DNS server is not an IPv4 address.
    DnsServer = 6,
    /// The gateway's address is not an IPv4 address.
    Gateway = 7,
}

impl From<TunnelProblem> for u8 {
    fn from(problem: TunnelProblem) -> Self {
        problem as Self
    }
}

impl TryFrom<u8> for TunnelProblem {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::Address),
            2 => Ok(Self::Netmask),
            3 => Ok(Self::Mtu),
            4 => Ok(Self::Network),
            5 => Ok(Self::FullTunnel),
            6 => Ok(Self::DnsServer),
            7 => Ok(Self::Gateway),
            _ => Err(DecodeError),
        }
    }
}

/// A step of applying tunnel settings, with the number it has in a message.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum TunnelSetupStep {
    /// Reading the network the device is on.
    Network = 1,
    /// Giving the tunnel device its address and MTU.
    Device = 2,
    /// Adding the routes that go around the tunnel.
    ExceptionRoutes = 3,
    /// Adding the routes that go through the tunnel.
    TunnelRoutes = 4,
    Dns = 5,
}

impl From<TunnelSetupStep> for u8 {
    fn from(step: TunnelSetupStep) -> Self {
        step as Self
    }
}

impl TryFrom<u8> for TunnelSetupStep {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::Network),
            2 => Ok(Self::Device),
            3 => Ok(Self::ExceptionRoutes),
            4 => Ok(Self::TunnelRoutes),
            5 => Ok(Self::Dns),
            _ => Err(DecodeError),
        }
    }
}

/// The state of the exception routes, as it changed.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExceptionRouteStateChange {
    /// The network the device is on; none while it is on none.
    pub network: Option<DeviceNetwork>,
    /// The targets the Helper could not give a route.
    pub failed: Vec<Ipv4Network>,
}

/// The network the device is on, as the Helper shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceNetwork {
    /// The name the user knows the network by, such as `Wi-Fi`.
    pub name: String,
    /// The device's address on the network.
    pub address: Ipv4Addr,
    pub network: Ipv4Network,
    /// Where the device sends what goes to other networks.
    pub router: Ipv4Addr,
}

/// An IPv4 network: an address and how many of its bits name the network. A host is a network of
/// 32 bits.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(try_from = "WrittenIpv4Network")]
pub struct Ipv4Network {
    address: Ipv4Addr,
    prefix_length: u8,
}

impl Ipv4Network {
    /// The network of `prefix_length` bits at `address`, when that is at most 32. The bits after
    /// the prefix are kept as they are.
    #[must_use]
    pub fn new(address: Ipv4Addr, prefix_length: u8) -> Option<Self> {
        (prefix_length <= 32).then_some(Self {
            address,
            prefix_length,
        })
    }

    /// The network of the one host `address`.
    #[must_use]
    pub fn host(address: Ipv4Addr) -> Self {
        Self {
            address,
            prefix_length: 32,
        }
    }

    /// The network of `prefix_length` bits that holds `address`, with the bits after the prefix
    /// cleared, when that is at most 32.
    #[must_use]
    pub fn holding(address: Ipv4Addr, prefix_length: u8) -> Option<Self> {
        let network = Self::new(address, prefix_length)?;
        Some(Self {
            address: Ipv4Addr::from(u32::from(address) & network.mask()),
            prefix_length,
        })
    }

    #[must_use]
    pub fn address(&self) -> Ipv4Addr {
        self.address
    }

    /// How many bits of the address name the network.
    #[must_use]
    pub fn prefix_length(&self) -> u8 {
        self.prefix_length
    }

    /// Whether the bits after the prefix are all clear.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        u32::from(self.address) & !self.mask() == 0
    }

    /// Whether `address` is in the network.
    #[must_use]
    pub fn contains_address(&self, address: Ipv4Addr) -> bool {
        (u32::from(address) ^ u32::from(self.address)) & self.mask() == 0
    }

    /// Whether all of `other` is in the network.
    #[must_use]
    pub fn contains(&self, other: &Self) -> bool {
        other.prefix_length >= self.prefix_length && self.contains_address(other.address)
    }

    /// Whether the two networks share an address, which means one holds the other.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.contains(other) || other.contains(self)
    }

    fn mask(self) -> u32 {
        u32::MAX
            .checked_shl(32 - u32::from(self.prefix_length))
            .unwrap_or(0)
    }
}

/// `10.30.170.0/24`.
impl fmt::Display for Ipv4Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.address, self.prefix_length)
    }
}

/// An IPv4 network as a message or a record holds it, before its prefix is checked.
#[derive(Deserialize)]
struct WrittenIpv4Network {
    address: Ipv4Addr,
    prefix_length: u8,
}

impl TryFrom<WrittenIpv4Network> for Ipv4Network {
    type Error = DecodeError;

    fn try_from(written: WrittenIpv4Network) -> Result<Self, DecodeError> {
        Self::new(written.address, written.prefix_length).ok_or(DecodeError)
    }
}

/// The Helper is stopping because it was asked to.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HelperStopping {}

/// One message as it arrived on the OS connection, not read yet.
pub struct ChannelMessage(pub Vec<u8>);

/// One recorded line about a session, as the Helper sends it to the apps on the log channel.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogLine {
    /// When the line was recorded, in milliseconds since the start of 1970.
    pub time: u64,
    pub session: SessionId,
    pub source: LogSource,
    pub level: LogLevel,
    pub text: String,
}

/// Who wrote a recorded line, with the number it has in a message.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum LogSource {
    /// `OpenConnect`.
    Vpn = 1,
    Helper = 2,
    /// The app, whose lines are not sent in a message.
    App = 3,
}

impl From<LogSource> for u8 {
    fn from(source: LogSource) -> Self {
        source as Self
    }
}

impl TryFrom<u8> for LogSource {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::Vpn),
            2 => Ok(Self::Helper),
            _ => Err(DecodeError),
        }
    }
}

/// How serious a recorded line is, with the number it has in a message.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum LogLevel {
    Info = 1,
    Error = 2,
}

impl From<LogLevel> for u8 {
    fn from(level: LogLevel) -> Self {
        level as Self
    }
}

impl TryFrom<u8> for LogLevel {
    type Error = DecodeError;

    fn try_from(number: u8) -> Result<Self, DecodeError> {
        match number {
            1 => Ok(Self::Info),
            2 => Ok(Self::Error),
            _ => Err(DecodeError),
        }
    }
}

#[cfg(test)]
mod tests;
