use std::io;
use std::sync::mpsc::Sender;
use std::time::SystemTime;

use fvm_common_base::protocol::{
    AppRequest, AppResponse, ExceptionRouteStateChange, RequestKind, SessionId, VpnStateChange,
};

use crate::ui::{
    ExistingSettingsOutcome, OsError, Secret, SettingSaveFailure, Settings, SettingsProblem,
    UserAction,
};

/// One request to the main service, with everything it takes to act on it.
pub enum ServiceMessage {
    /// The user did something in the UI.
    UserActed(UserAction),
    /// A request is to be sent to the Helper.
    HelperRequested(AppRequest),
    /// The Helper is connected.
    HelperConnected,
    /// The connection to the Helper closed.
    HelperDisconnected,
    /// The Helper could not be started or reached.
    HelperStartFailed(HelperStartFailure),
    /// The Helper answered a request.
    HelperReplied(AppResponse),
    /// A request of this kind could not be sent to the Helper, or the connection closed before its
    /// answer.
    HelperUnanswered(RequestKind),
    /// The Helper told of a change of the VPN connection state.
    HelperVpnStateChanged(VpnStateChange),
    /// The Helper told of a change of the exception routes' state.
    HelperExceptionRouteStateChanged(ExceptionRouteStateChange),
    /// The VPN account is needed to make a connection.
    VpnAccountNeeded,
    /// The VPN account to connect with.
    VpnAccountReady(VpnAccount),
    /// The gateway asked for an OTP.
    OtpNeeded(OtpNeed),
    /// The OTP asked for is no longer needed.
    OtpNoLongerNeeded,
    /// The OTP the gateway asked for.
    OtpReady(Otp),
    /// The OTP could not be got.
    OtpUnavailable(OtpFailure),
    /// Whether the accounts are ready to be used changed.
    AccountStateChanged(AccountState),
    /// The Gmail connection test ended.
    GmailTested(GmailTestOutcome),
    /// What the UI shows about the connection changed.
    ConnectionStateChanged(ConnectionState),
    /// The connection ended.
    ConnectionEnded,
    /// The connection is to be ended so that an update can be installed.
    DisconnectForInstallAsked,
    /// The installation the connection was ended for was given up.
    InstallAbandoned,
    /// The settings were read or changed; it carries all of them.
    SettingsChanged(Box<Settings>),
    /// What is wrong in the settings file changed.
    SettingsProblemFound(SettingsProblem),
    /// A change of a setting was not saved.
    SettingSaveFailed(SettingSaveFailure),
    /// The VPN password was read from the settings of an existing VPN client.
    VpnPasswordRead(Secret),
    /// Loading the settings of an existing VPN client ended.
    ExistingSettingsLoaded(ExistingSettingsOutcome),
    /// The app state that was kept from the last run.
    AppStateLoaded(AppState),
    /// A value of the app state is to be kept for the next run.
    AppStateChanged(AppStateValue),
    /// What the UI shows about updates changed.
    UpdateStateChanged(UpdateState),
    /// The time moved into or out of the schedule.
    ScheduleStateChanged(ScheduleState),
    /// The user left the device alone or came back to it.
    IdleStateChanged(IdleState),
    /// The device went to sleep or woke up.
    SleepStateChanged(SleepState),
    /// Something the user is to be notified of.
    NoticeRaised(Notice),
    /// The app can quit now.
    QuitReady,
    /// The app was asked to stop.
    StopRequested,
}

/// Why the Helper could not be started or reached, and at which step.
pub enum HelperStartFailure {
    /// The Helper's service could not be made to run.
    Service(HelperServiceFailure),
    /// The connection to the Helper could not be made.
    Connection(io::Error),
    /// The negotiation with the Helper failed.
    Negotiation(NegotiationFailure),
    /// The Helper told it was stopping, and the connection to it closed.
    HelperStopped,
}

/// Why the Helper's service could not be made to run.
#[derive(Debug, PartialEq, Eq)]
pub enum HelperServiceFailure {
    NotInstalled,
    /// The service is turned off.
    Disabled,
    /// The user may not start the service.
    NoPermission,
    /// The service stopped after it was asked to start.
    StoppedWhileStarting,
    /// The OS refused with the error of this code.
    Os(i32),
}

/// Why the negotiation with the Helper failed.
#[derive(Debug, PartialEq, Eq)]
pub enum NegotiationFailure {
    /// The connection ended without an answer.
    Closed,
    /// The answer cannot be read.
    Unreadable,
    /// The answer's protocol version, which the app does not speak.
    Version(u32),
}

/// The user name and the password to connect with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct VpnAccount {
    pub username: String,
    pub password: Secret,
}

/// The session that needs an OTP and when the gateway asked for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OtpNeed {
    pub session: SessionId,
    /// When the app learned that the gateway asked, by the device's clock.
    pub asked_at: SystemTime,
}

/// An OTP read from the OTP mail.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Otp {
    pub session: SessionId,
    pub code: Secret,
}

/// Why the OTP could not be got.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OtpFailure {
    pub session: SessionId,
    pub reason: OtpFailureReason,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum OtpFailureReason {
    /// No OTP mail arrived while the OTP was valid.
    NotArrived,
    /// No OTP mail arrived while the OTP was valid, and one is in the spam folder.
    InSpam,
    /// The Google account is not linked any more.
    NotLinked,
    /// Google refused the request, or the last check before the OTP's time ran out failed.
    Google(GoogleFailure),
}

/// How a request to Google failed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum GoogleFailure {
    /// Google no longer takes the linked account's token, which is then removed.
    TokenInvalid(GoogleError),
    /// Google refused the app's OAuth client.
    ClientRefused(GoogleError),
    /// The Gmail API refused the request.
    ApiRefused(GoogleError),
    /// Google answered with an error that may pass, or with an answer the app does not take.
    Failed(GoogleError),
    /// Google could not be reached; the network error.
    Unreachable(String),
}

/// What Google answered to a failed request.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct GoogleError {
    pub status: u16,
    /// Google's error and its description, untranslated.
    pub text: String,
}

/// Whether the VPN account and the mail account are ready, and what is missing. Each part
/// changes only by what happens to its own account.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AccountState {
    pub vpn: VpnAccountState,
    pub google: GoogleAccountState,
}

/// The VPN account: the user name in the settings, and the password in the secret store of the
/// OS.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct VpnAccountState {
    pub username_missing: bool,
    /// Whether a password is kept for the user name at the server; false while either is not set.
    pub password_kept: bool,
    /// Why the password was not saved the last time, until it is saved again.
    pub save_failure: Option<PasswordSaveFailure>,
}

/// Why the VPN password was not saved.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum PasswordSaveFailure {
    /// The user name or the server is not set, so there is no account to keep it for.
    NoAccount,
    /// The secret store of the OS refused it.
    Store(OsError),
}

/// The Google account the OTP mails are read through.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct GoogleAccountState {
    pub gmail_address_missing: bool,
    /// Whether the app was built without a Google OAuth client.
    pub client_missing: bool,
    pub link: GoogleLink,
    /// Why the last linking or unlinking failed, or why the link ended because Google no longer
    /// took the token; cleared when linking starts and when unlinking succeeds.
    pub last_failure: Option<GoogleLinkFailure>,
    /// Why getting ready to read the OTP mail failed when a connection or the Gmail test last
    /// tried, until such a try succeeds or the account changes. Never a token Google no longer
    /// takes, which ends the link instead.
    pub otp_preparation_failure: Option<GoogleFailure>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GoogleLink {
    NotLinked,
    /// The sign-in is open in the browser.
    SigningIn,
    /// A token is kept for the Gmail address in the settings.
    Linked,
}

/// Why linking or unlinking the Google account failed, or why the link ended.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum GoogleLinkFailure {
    NoGmailAddress,
    NoClient,
    /// The app could not take the sign-in's answer on this device.
    ListenFailed(OsError),
    /// The browser could not be opened.
    BrowserFailed(OsError),
    /// The user cancelled the sign-in in the browser.
    Cancelled,
    /// Google ended the sign-in with an error in the browser; Google's error and its description.
    SignInFailed(String),
    /// Google gave no token that keeps working.
    NoRefreshToken,
    /// The user did not grant reading and moving the Gmail messages.
    MissingGrant,
    /// The user signed in with an account other than the Gmail address in the settings.
    OtherAccount {
        signed_in: String,
    },
    /// A request to Google failed.
    Google(GoogleFailure),
    /// The token could not be kept in the secret store of the OS.
    StoreFailed(OsError),
    /// The token could not be removed from the secret store of the OS; the account stays linked.
    UnlinkFailed(OsError),
}

/// How the Gmail connection test ended.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum GmailTestOutcome {
    /// The mailbox was reached; the address Google gave for the account.
    Reached {
        address: String,
    },
    NoGmailAddress,
    NoClient,
    NotLinked,
    Failed(GoogleFailure),
}

/// What the UI shows about the connection: state, times, tunnel address, stage and reason.
pub struct ConnectionState;

/// The values the app keeps from one run to the next.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct AppState {
    /// The version the user was last told of as new.
    pub last_notified_version: Option<String>,
    /// The version an installation was started for, until the next run worked out how it ended.
    pub install_target_version: Option<String>,
    /// Whether the VPN was connected when the installation started.
    pub connected_before_update: bool,
}

/// One value of the app state, to be kept for the next run.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AppStateValue {
    LastNotifiedVersion(Option<String>),
    InstallTargetVersion(Option<String>),
    ConnectedBeforeUpdate(bool),
}

/// What the UI shows about updates: version, progress and failure.
pub struct UpdateState;

/// Whether the time is in the schedule, and when the next start is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScheduleState {
    /// The schedule is turned off.
    Off,
    /// The time is in the schedule.
    Inside {
        end: SystemTime,
        /// Whether a start that came brought the time into the schedule, and not the app's start
        /// or a change of the settings.
        started: bool,
    },
    /// The time is not in the schedule.
    Outside {
        /// None when no day is chosen.
        next_start: Option<SystemTime>,
    },
}

/// Whether the user is away from the device: its screen is locked or off, or it sleeps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdleState {
    InUse,
    Away,
}

/// Whether the device is asleep.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SleepState {
    Asleep,
    Awake,
}

/// What the user is to be notified of.
pub struct Notice;

/// Puts messages into the main service's queue.
pub struct ServiceClient;

impl ServiceClient {
    /// Creates a client of the main service's queue.
    #[must_use]
    pub fn new(_queue: Sender<ServiceMessage>) -> Self {
        todo!("keep the sending end of the main service's queue");
    }

    /// Puts one message into the main service's queue.
    pub fn push(&self, _message: ServiceMessage) {
        todo!("put the message into the main service's queue");
    }
}
