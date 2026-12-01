pub mod channel;
pub mod encoding;
pub mod negotiation;

use std::fmt;
use std::net::Ipv4Addr;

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
