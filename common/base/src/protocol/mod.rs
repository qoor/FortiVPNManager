pub mod channel;
pub mod encoding;
pub mod negotiation;

use std::fmt;

use serde::{Deserialize, Serialize};

use self::encoding::DecodeError;

/// What names one VPN session to the app, the Helper and the logs: a number, written as ten digits.
#[derive(Clone, Copy, Serialize, Deserialize)]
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
pub struct ConnectRequest {}

/// Asks for a new session to be opened in place of one that is up.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshRequest {}

/// Asks for one session to be ended.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisconnectRequest {}

/// The OTP for a session that is waiting for one.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OtpSubmission {}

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
pub struct ExceptionRulesWriteRequest {}

/// Asks for a downloaded installer to be made ready to install.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdatePrepareRequest {}

/// Asks for the prepared update to be installed.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateInstallRequest {}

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
pub struct ConnectResponse {}

/// The Helper's answer to a request for a session in place of one that is up.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshResponse {}

/// The Helper's answer to a request for a session to be ended.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisconnectResponse {}

/// The Helper's answer to an OTP.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OtpSubmissionResponse {}

/// The Helper's answer with the sessions the user has.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionListResponse {}

/// The Helper's answer with the user's exception rules and the state of their routes.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExceptionRulesReadResponse {}

/// The Helper's answer to the user's exception rules.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExceptionRulesWriteResponse {}

/// The Helper's answer to a request for an installer to be made ready.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdatePrepareResponse {}

/// The Helper's answer to a request for the prepared update to be installed.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateInstallResponse {}

/// The Helper's answer with the update that is prepared.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedUpdateReadResponse {}

/// The Helper's answer to a request for the prepared update to be deleted.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedUpdateDiscardResponse {}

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

/// A change of a VPN connection's state.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VpnStateChange {}

/// A change of the state of the exception routes.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExceptionRouteStateChange {}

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
