use std::fmt;

use fvm_common_base::protocol::{
    ExceptionRouteStateChange, Ipv4Network, RuleList, RuleProblem, RuleRefusal,
};
use fvm_common_base::validation::{HostProblem, TextProblem};

/// What the user did in the UI, sorted by the feature that acts on it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum UserAction {
    Connection(ConnectionAction),
    Config(ConfigAction),
    Auth(AuthAction),
    Update(UpdateAction),
}

/// What the user did about the connection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConnectionAction {
    Connect,
    Disconnect,
    ReconnectNow,
    Quit,
}

/// What the user did about the settings.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ConfigAction {
    Change(SettingChange),
    /// Load the settings of the VPN client already set up on the device.
    LoadExisting,
    /// Read the settings again, and what the OS says of opening the app at login.
    Reload,
}

/// What the user did about the accounts.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AuthAction {
    SaveVpnPassword(Secret),
    LinkGoogleAccount(SignInPages),
    UnlinkGoogleAccount,
    TestGmail,
}

/// The texts of the pages the browser shows when the Google sign-in comes back, in the UI's
/// language.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SignInPages {
    /// The sign-in came back with what the app asked for.
    pub completed: String,
    /// The sign-in was cancelled or refused in the browser.
    pub not_completed: String,
    /// The browser sent a request the app does not take.
    pub invalid: String,
}

/// What the user did about updates.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UpdateAction {
    Check,
    StartDownload,
    CancelDownload,
    StartInstall,
}

/// The setting the user changed and its new value, as the UI took it; the settings manager checks
/// it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SettingChange {
    /// The server field: `host` or `host:port`.
    Server(String),
    Username(String),
    GmailAddress(String),
    AutoConnectOnLaunch(bool),
    SessionMaxMinutes(i64),
    ProactiveReconnect(bool),
    ProactiveMarginMinutes(i64),
    /// Whether the schedule is used.
    Schedule(bool),
    /// One day of the schedule chosen or left out.
    ScheduleDay {
        day: Weekday,
        selected: bool,
    },
    ScheduleHours {
        start: TimeOfDay,
        end: TimeOfDay,
    },
    AwayMinutes(i64),
    /// Every row of the networks the exception rules apply on, as the user wrote them.
    ExceptionNetworks(Vec<String>),
    /// Every row of the exception targets, as the user wrote them.
    ExceptionTargets(Vec<String>),
    OpenAtLogin(bool),
}

impl SettingChange {
    /// The kind of the setting the change is of.
    #[must_use]
    pub fn kind(&self) -> SettingKind {
        match self {
            Self::Server(_) => SettingKind::Server,
            Self::Username(_) => SettingKind::Username,
            Self::GmailAddress(_) => SettingKind::GmailAddress,
            Self::AutoConnectOnLaunch(_) => SettingKind::AutoConnectOnLaunch,
            Self::SessionMaxMinutes(_) => SettingKind::SessionMaxMinutes,
            Self::ProactiveReconnect(_) => SettingKind::ProactiveReconnect,
            Self::ProactiveMarginMinutes(_) => SettingKind::ProactiveMarginMinutes,
            Self::Schedule(_) => SettingKind::Schedule,
            Self::ScheduleDay { .. } => SettingKind::ScheduleDay,
            Self::ScheduleHours { .. } => SettingKind::ScheduleHours,
            Self::AwayMinutes(_) => SettingKind::AwayMinutes,
            Self::ExceptionNetworks(_) => SettingKind::ExceptionNetworks,
            Self::ExceptionTargets(_) => SettingKind::ExceptionTargets,
            Self::OpenAtLogin(_) => SettingKind::OpenAtLogin,
        }
    }
}

/// The kinds of setting the user can change.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingKind {
    Server,
    Username,
    GmailAddress,
    AutoConnectOnLaunch,
    SessionMaxMinutes,
    ProactiveReconnect,
    ProactiveMarginMinutes,
    Schedule,
    ScheduleDay,
    ScheduleHours,
    AwayMinutes,
    ExceptionNetworks,
    ExceptionTargets,
    OpenAtLogin,
}

/// A secret, such as a password, kept in memory only. Its debug form leaves the value out.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    #[must_use]
    pub fn new(value: String) -> Self {
        Self(value)
    }

    /// The secret's value.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

/// `Secret(..)`.
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// What the UI is to show, as the main service hands it on.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum UiUpdate {
    Settings(Box<Settings>),
    SettingsProblem(SettingsProblem),
    SettingNotSaved(SettingSaveFailure),
    ExistingSettingsLoaded(ExistingSettingsOutcome),
    ExceptionRouteState(ExceptionRouteStateChange),
}

/// All the settings as they are now, with what the UI shows them by.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Settings {
    pub vpn: VpnSettings,
    pub otp: OtpSettings,
    pub connection: ConnectionSettings,
    pub exception_rules: ExceptionRules,
    pub open_at_login: OpenAtLogin,
    /// Whether config.yaml has an error, which keeps the VPN from being connected. The settings are
    /// then the last ones the file held without an error.
    pub file_has_error: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct VpnSettings {
    /// The gateway's host name or IPv4 address; empty when not set.
    pub host: String,
    pub port: u16,
    /// The server field: the host, followed by `:` and the port when the port is not 443.
    pub server_text: String,
    /// Empty when not set.
    pub username: String,
    /// Whether the tunnel may go over DTLS.
    pub dtls: bool,
    /// The gateway certificates trusted, newest first, as `pin-sha256:` and the base64 of a
    /// SHA-256 hash.
    pub trusted_cert_pins: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OtpSettings {
    /// The Gmail address the OTP mails come to; empty when not set.
    pub gmail_address: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ConnectionSettings {
    pub auto_connect_on_launch: bool,
    /// How long the server keeps a session.
    pub session_max_minutes: Minutes,
    /// Whether to reconnect before the session's maximum time runs out.
    pub proactive_reconnect: bool,
    /// How long before the session's maximum time runs out to reconnect. Also less than the
    /// session's maximum minutes.
    pub proactive_margin_minutes: Minutes,
    pub schedule: Schedule,
}

/// Connecting at `start` on `days`. After `end`, reconnecting stops once the user has been away for
/// `away_minutes`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Schedule {
    pub enabled: bool,
    /// Monday first, without repeats.
    pub days: Vec<Weekday>,
    /// Earlier than `end`.
    pub start: TimeOfDay,
    pub end: TimeOfDay,
    pub away_minutes: Minutes,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Weekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

/// A local wall-clock time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TimeOfDay {
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
}

/// A setting in minutes with the range it may take.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Minutes {
    pub value: i64,
    pub minimum: i64,
    pub maximum: i64,
}

/// The exception rules, as the Helper takes them and as the UI shows them.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ExceptionRules {
    /// The networks the rules apply on.
    pub networks: Vec<Ipv4Network>,
    /// The hosts and networks that go around the VPN.
    pub targets: Vec<Ipv4Network>,
    /// `networks` as the UI shows them: a host without `/32`.
    pub network_rows: Vec<String>,
    /// `targets` as the UI shows them: a host without `/32`.
    pub target_rows: Vec<String>,
}

/// Whether the OS opens the app at login.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpenAtLogin {
    /// This copy of the app is not the installed one, which alone can be opened at login.
    Unavailable,
    Off,
    On {
        /// Whether the user still has to allow it in the OS's settings.
        requires_approval: bool,
    },
}

/// A change of a setting that was not saved, and why.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SettingSaveFailure {
    pub setting: SettingKind,
    pub reason: SaveFailureReason,
}

/// Why a change of a setting was not saved.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SaveFailureReason {
    /// config.yaml has an error, so it is not written over.
    FileHasError,
    /// config.yaml was written by a newer app, so it is never written over.
    NewerSchemaVersion,
    /// The value breaks a rule.
    Value(ValueProblem),
    /// Rows of the list break a rule: every such row.
    Rows(Vec<RowProblem>),
    /// config.yaml could not be written.
    Write(OsError),
    /// The OS did not turn opening at login on or off.
    OpenAtLogin(OsError),
}

/// The rule one value breaks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ValueProblem {
    /// The number is outside the range.
    OutOfRange { minimum: i64, maximum: i64 },
    /// The proactive reconnect margin is not less than the session's maximum minutes.
    MarginNotLessThanSession { margin: i64, session: i64 },
    /// The schedule's end is not after its start.
    EndNotAfterStart { start: TimeOfDay, end: TimeOfDay },
    /// The hour is above 23 or the minute above 59.
    InvalidTime,
    /// The server's host breaks a rule.
    Host(HostProblem),
    /// The port in the server field is not a number from 1 to 65535.
    InvalidPort,
    /// The text breaks a rule.
    Text(TextProblem),
    /// The text holds a character config.yaml does not take in a value, as its Unicode scalar
    /// value.
    InvalidCharacter { scalar: u32 },
    /// The server's IPv4 address is one of the exception targets.
    ServerIsExceptionTarget,
}

/// The rule a row of an exception rule list breaks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RowProblem {
    /// The row's place in its list, counted from 0.
    pub index: usize,
    pub kind: RowProblemKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowProblemKind {
    /// Not an IPv4 address, nor an IPv4 address, `/` and a prefix length of at most 32.
    Malformed,
    /// It breaks a rule the Helper also checks.
    Rule(RuleProblem),
    /// It is the same as an earlier row.
    Duplicate,
    /// It is the VPN server's IPv4 address, which cannot be an exception target.
    VpnServerAddress,
}

/// The OS error of an operation that failed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OsError {
    /// The OS's code of the error, when it gave one.
    pub code: Option<i64>,
    /// The OS's description of the error.
    pub text: String,
}

/// What is wrong in config.yaml and where.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SettingsProblem {
    /// Why the settings could not be read from the file.
    pub error: Option<SettingsError>,
    /// What was ignored or noticed in the file, in file order.
    pub warnings: Vec<SettingsWarning>,
    /// The entry of the exception rules the Helper refused.
    pub refused_rule: Option<RuleRefusal>,
}

/// Why the settings could not be read from config.yaml.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SettingsError {
    File(FileError),
    Content(ContentError),
}

/// Why a file could not be read or written.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FileError {
    /// The OS refused the operation.
    Os(OsError),
    NotRegularFile,
    /// The file is a symbolic link to nothing.
    DanglingSymlink,
}

/// The rule the content of config.yaml breaks, and where.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ContentError {
    pub position: Position,
    pub kind: ContentErrorKind,
}

/// A place in config.yaml.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Position {
    /// Counted from 1.
    pub line: usize,
    /// Counted from 1, in Unicode scalar values.
    pub column: usize,
}

/// The rule the content of config.yaml breaks. A path such as `vpn.port` names a key as the file
/// writes it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ContentErrorKind {
    InvalidUtf8,
    /// A character the file may not hold anywhere, as its Unicode scalar value.
    DisallowedCharacter {
        scalar: u32,
    },
    /// Any other syntax error, as the YAML parser describes it.
    Syntax {
        problem: String,
    },
    MultipleDocuments,
    DuplicateKey {
        key: String,
    },
    RootNotMapping,
    AnchorOrAlias,
    MergeKey,
    ExplicitTag {
        tag: String,
    },
    ComplexKey,
    TypeMismatch {
        path: String,
        expected: ValueKind,
    },
    /// An unquoted number in a form other than a plain decimal, such as `0443`.
    InvalidInteger {
        path: String,
        raw: String,
    },
    /// An unquoted boolean other than `true` or `false`, such as `yes`.
    InvalidBoolean {
        path: String,
        raw: String,
    },
    QuotedNumber {
        path: String,
        raw: String,
    },
    QuotedBoolean {
        path: String,
        raw: String,
    },
    /// `allowed` as the file writes them.
    InvalidChoice {
        path: String,
        raw: String,
        allowed: Vec<String>,
    },
    OutOfRange {
        path: String,
        raw: String,
        minimum: i64,
        maximum: i64,
    },
    MarginNotLessThanSession {
        margin: i64,
        session: i64,
    },
    InvalidTime {
        path: String,
        raw: String,
    },
    ScheduleEndNotAfterStart {
        start: TimeOfDay,
        end: TimeOfDay,
    },
    /// A character a string value may not hold, as its Unicode scalar value.
    InvalidCharacter {
        path: String,
        scalar: u32,
    },
    /// The file was written by a newer app.
    NewerSchemaVersion {
        version: i64,
    },
    InvalidHost {
        path: String,
        problem: HostProblem,
    },
    /// A row of an exception rule list breaks a rule; its place is counted in the file.
    ExceptionRow {
        list: RuleList,
        problem: RowProblem,
    },
}

/// The kind of value a key takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ValueKind {
    Mapping,
    Sequence,
    String,
    Integer,
    Boolean,
}

/// Something in config.yaml that was ignored or noticed without refusing the file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SettingsWarning {
    /// Where it is, for what has a place in the file.
    pub position: Option<Position>,
    pub kind: SettingsWarningKind,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SettingsWarningKind {
    /// A key this version does not use. The app's next write leaves it out.
    UnknownKey {
        path: String,
    },
    /// A certificate that is not `pin-sha256:` and the base64 of a SHA-256 hash; its place in the
    /// list, counted from 0.
    InvalidCertificatePin {
        index: usize,
    },
    DuplicateCertificatePin {
        index: usize,
    },
    /// Only the first `limit` certificates are used.
    TooManyCertificatePins {
        limit: usize,
    },
    /// A row the same as an earlier row of its list; its place in the file's list, counted from 0.
    DuplicateExceptionRow {
        list: RuleList,
        index: usize,
    },
    /// The file's permission bits are other than 0600; the app's next write sets them to 0600.
    LoosePermissions {
        mode: u32,
    },
}

/// What was loaded from the settings of an existing VPN client, or why nothing was.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ExistingSettingsOutcome {
    Loaded(LoadedExistingSettings),
    NotLoaded(ExistingSettingsFailure),
}

/// What loading the settings of an existing VPN client put in the settings.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LoadedExistingSettings {
    /// Where the settings were read from: the path of the client's file, or the name of its
    /// connection.
    pub source: String,
    pub host: String,
    pub port: u16,
    /// Empty when not set.
    pub username: String,
    /// Whether the client's settings held a password.
    pub password_found: bool,
    /// How many gateway certificates the settings now trust.
    pub certificate_count: usize,
    /// The keys of the client's settings the app does not take, each once, in the source's order.
    pub ignored_keys: Vec<String>,
}

/// Why the settings of an existing VPN client were not loaded.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ExistingSettingsFailure {
    /// No VPN client's settings were found.
    NoSource,
    /// The client's settings were found but could not be read.
    Unreadable(OsError),
    /// The client's settings hold no server address.
    NoServerAddress,
    /// The values could not be saved.
    Save(SaveFailureReason),
}
