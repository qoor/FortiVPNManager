mod browser;
mod gmail_api;
mod loopback;
mod oauth;
mod otp_mail;
mod rules;
mod secret_store;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime};

use fvm_common_base::protocol::{LogLevel, SessionId};
use fvm_user_log::LogManager;
use fvm_user_protocol::service::{
    AccountState, GmailTestOutcome, GoogleAccountState, GoogleError, GoogleFailure, GoogleLink,
    GoogleLinkFailure, Otp, OtpFailure, OtpFailureReason, OtpNeed, PasswordSaveFailure,
    ServiceClient, ServiceMessage, VpnAccount, VpnAccountState,
};
use fvm_user_protocol::ui::{AuthAction, OsError, Secret, Settings, SignInPages};
use reqwest::blocking::{Client, RequestBuilder};
use rustls::ClientConfig;
use rustls_platform_verifier::BuilderVerifierExt;

use self::browser::Browser;
use self::gmail_api::{ApiError, MessageMetadata};
use self::loopback::{SignInEnd, SignInWait};
use self::oauth::Grant;
use self::rules::{CHECK_INTERVAL, Clocks, OTP_VALIDITY, TOKEN_MARGIN};
use self::secret_store::SecretStore;

/// The app's Google OAuth client, built in from `.env`; empty when the build had none.
const CLIENT: oauth::Client<'static> = oauth::Client {
    id: env!("FVM_GOOGLE_CLIENT_ID"),
    secret: env!("FVM_GOOGLE_CLIENT_SECRET"),
};

/// One piece of work for the auth manager.
pub enum AuthWork {
    /// What the user did about the accounts.
    User(AuthAction),
    /// Give the VPN account to connect with.
    GiveVpnAccount,
    /// Get the OTP the gateway asked for.
    FetchOtp(OtpNeed),
    /// Give up the OTP that was asked for.
    CancelOtp,
    SettingsChanged(Box<Settings>),
    Stop,
}

/// What the manager's queue holds: the work from outside, and the end of the sign-ins the
/// manager started.
enum Work {
    Outside(AuthWork),
    SignInEnded { number: u64, end: SignInEnd },
}

/// The accounts a connection needs: the VPN account, and the mail account the OTP arrives at.
pub struct AuthManager {
    service: ServiceClient,
    queue: Sender<Work>,
    work: Mutex<Receiver<Work>>,
    http: OnceLock<Client>,
    state: Mutex<State>,
}

/// What the manager keeps from one piece of work to the next.
struct State {
    /// The account settings, once the settings came.
    accounts: Option<Accounts>,
    vpn: VpnAccountState,
    google: GoogleAccountState,
    reported: Option<AccountState>,
    sign_in: Option<SignIn>,
    /// The number of the last sign-in started.
    sign_ins: u64,
    access_token: Option<AccessToken>,
    /// Where the mailbox was when the VPN account was last given.
    bookmark: Option<Bookmark>,
    otp: Option<OtpWait>,
}

#[derive(Clone, PartialEq, Eq)]
struct Accounts {
    username: String,
    host: String,
    /// Empty when not set.
    gmail_address: String,
}

/// A Google sign-in open in the browser.
struct SignIn {
    number: u64,
    wait: SignInWait,
    verifier: String,
    redirect_uri: String,
}

struct AccessToken {
    gmail_address: String,
    token: Secret,
    expires_at: Instant,
}

/// The point in the mailbox's history the OTP mail is looked for after.
struct Bookmark {
    gmail_address: String,
    history_id: String,
    clocks: Clocks,
}

/// An OTP waited for.
struct OtpWait {
    session: SessionId,
    asked_at: SystemTime,
    gmail_address: String,
    /// When the OTP stops being valid.
    deadline: Instant,
    next_check: Instant,
    checks: u32,
    /// What was read of the mailbox; None until it has a bookmark.
    mailbox: Option<Mailbox>,
    /// Why the last check of the mailbox that ended in time failed; None when it succeeded.
    last_failure: Option<GoogleFailure>,
}

/// The mailbox read from a bookmark on.
struct Mailbox {
    clocks: Clocks,
    /// The earliest arrival, by Google's clock, of the OTP mail.
    earliest: SystemTime,
    /// The history ID the added messages are listed from.
    cursor: String,
    seen: Vec<String>,
    /// The added messages whose metadata is not read yet.
    pending: Vec<String>,
    messages: Vec<MessageMetadata>,
}

/// Why the Google account could not be used.
enum Failure {
    /// No token is kept for the account.
    NotLinked,
    Google(GoogleFailure),
}

impl From<GoogleFailure> for Failure {
    fn from(failure: GoogleFailure) -> Self {
        Self::Google(failure)
    }
}

/// A reply of Google.
struct Reply {
    status: u16,
    /// When the reply came, by the device's clock.
    received_at: SystemTime,
    /// The reply's HTTP Date.
    date: Option<SystemTime>,
    body: Vec<u8>,
}

impl AuthManager {
    /// Creates the manager with the client it tells the main service through.
    #[must_use]
    pub fn new(service: ServiceClient) -> Self {
        let (queue, work) = mpsc::channel();
        Self {
            service,
            queue,
            work: Mutex::new(work),
            http: OnceLock::new(),
            state: Mutex::new(State {
                accounts: None,
                vpn: VpnAccountState {
                    username_missing: true,
                    password_kept: false,
                    save_failure: None,
                },
                google: GoogleAccountState {
                    gmail_address_missing: true,
                    client_missing: CLIENT.id.is_empty(),
                    link: GoogleLink::NotLinked,
                    last_failure: None,
                    otp_preparation_failure: None,
                },
                reported: None,
                sign_in: None,
                sign_ins: 0,
                access_token: None,
                bookmark: None,
                otp: None,
            }),
        }
    }

    /// Makes what the manager needs before it can run: the HTTPS client for Google, which trusts
    /// the certificates the OS trusts. The secret store is read once the settings tell the
    /// accounts.
    ///
    /// # Panics
    ///
    /// Panics if the OS's trust store cannot be used, or if called twice.
    pub fn init(&self) {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let tls = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("aws-lc-rs supports the default protocol versions")
            .with_platform_verifier()
            .expect("the OS trust store is usable")
            .with_no_client_auth();
        let client = Client::builder()
            .tls_backend_preconfigured(tls)
            .build()
            .expect("the HTTPS client is built");
        self.http.set(client).expect("init runs once");
    }

    /// Puts one piece of work into the manager's queue.
    ///
    /// # Panics
    ///
    /// Panics if the other end of the queue is gone, which the manager holds.
    pub fn push(&self, work: AuthWork) {
        self.queue
            .send(Work::Outside(work))
            .expect("the manager holds the other end of its queue");
    }

    /// Takes the manager's work one at a time, and checks the mailbox while an OTP is waited for,
    /// until it is told to stop.
    pub fn run(&self) {
        loop {
            match self.next_work() {
                Some(Work::Outside(AuthWork::User(AuthAction::SaveVpnPassword(password)))) => {
                    self.save_vpn_password(&password);
                }
                Some(Work::Outside(AuthWork::User(AuthAction::LinkGoogleAccount(pages)))) => {
                    self.link_google_account(pages);
                }
                Some(Work::Outside(AuthWork::User(AuthAction::UnlinkGoogleAccount))) => {
                    self.unlink_google_account();
                }
                Some(Work::Outside(AuthWork::User(AuthAction::TestGmail))) => self.test_gmail(),
                Some(Work::Outside(AuthWork::GiveVpnAccount)) => self.give_vpn_account(),
                Some(Work::Outside(AuthWork::FetchOtp(need))) => self.fetch_otp(&need),
                Some(Work::Outside(AuthWork::CancelOtp)) => self.cancel_otp(),
                Some(Work::Outside(AuthWork::SettingsChanged(settings))) => {
                    self.apply_settings(&settings);
                }
                Some(Work::Outside(AuthWork::Stop)) => {
                    self.end_sign_in();
                    break;
                }
                Some(Work::SignInEnded { number, end }) => self.finish_sign_in(number, end),
                None => self.check_mail(),
            }
        }
    }

    /// Waits for the next work. While an OTP is waited for, the wait ends at the next check of the
    /// mailbox; None when that time comes first.
    fn next_work(&self) -> Option<Work> {
        let next_check = self
            .state
            .lock()
            .expect("no thread panicked with it")
            .otp
            .as_ref()
            .map(|wait| wait.next_check);
        let work = self.work.lock().expect("no thread panicked with it");
        let Some(next_check) = next_check else {
            return Some(
                work.recv()
                    .expect("the manager holds the other end of its queue"),
            );
        };
        match work.recv_timeout(next_check.saturating_duration_since(Instant::now())) {
            Ok(work) => Some(work),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                panic!("the manager holds the other end of its queue")
            }
        }
    }

    /// Keeps the VPN password for the account in the settings. An empty password leaves the one
    /// that is kept as it is.
    fn save_vpn_password(&self, password: &Secret) {
        if password.expose().is_empty() {
            return;
        }
        let item = self
            .state
            .lock()
            .expect("no thread panicked with it")
            .accounts
            .as_ref()
            .and_then(|accounts| rules::vpn_password_item(&accounts.username, &accounts.host));
        let failure = match item {
            None => Some(PasswordSaveFailure::NoAccount),
            Some(item) => Self::write_secret(&item, password).err().map(|error| {
                LogManager::record_app(
                    None,
                    LogLevel::Error,
                    &format!(
                        "the VPN password could not be kept: {}",
                        os_error_text(&error)
                    ),
                );
                PasswordSaveFailure::Store(error)
            }),
        };
        {
            let mut state = self.state.lock().expect("no thread panicked with it");
            if failure.is_none() {
                state.vpn.password_kept = true;
            }
            state.vpn.save_failure = failure;
        }
        self.report();
    }

    /// Opens the Google sign-in in the browser for the Gmail address in the settings, in place
    /// of one already open. Its end comes through the queue.
    fn link_google_account(&self, pages: SignInPages) {
        self.end_sign_in();
        let gmail_address = self.gmail_address();
        self.state
            .lock()
            .expect("no thread panicked with it")
            .google
            .last_failure = None;
        let started = if gmail_address.is_empty() {
            Err(GoogleLinkFailure::NoGmailAddress)
        } else if CLIENT.id.is_empty() {
            Err(GoogleLinkFailure::NoClient)
        } else {
            self.start_sign_in(&gmail_address, pages)
        };
        match started {
            Ok(()) => self.report(),
            Err(failure) => self.fail_link(failure),
        }
    }

    fn start_sign_in(
        &self,
        gmail_address: &str,
        pages: SignInPages,
    ) -> Result<(), GoogleLinkFailure> {
        let listen_failed = |error: std::io::Error| {
            GoogleLinkFailure::ListenFailed(OsError {
                code: error.raw_os_error().map(i64::from),
                text: error.to_string(),
            })
        };
        let listener = loopback::Listener::bind().map_err(listen_failed)?;
        let redirect_uri = listener.redirect_uri();
        let pkce = oauth::new_pkce();
        let state = oauth::new_state();
        let url = oauth::authorization_url(
            CLIENT.id,
            &redirect_uri,
            &state,
            &pkce.challenge,
            gmail_address,
        );
        let number = {
            let mut state = self.state.lock().expect("no thread panicked with it");
            state.sign_ins += 1;
            state.sign_ins
        };
        let queue = self.queue.clone();
        let wait = listener
            .wait(state, pages, move |end| {
                queue
                    .send(Work::SignInEnded { number, end })
                    .expect("the manager holds the other end of its queue");
            })
            .map_err(listen_failed)?;
        if let Err(error) = Self::open_in_browser(&url) {
            wait.stop();
            return Err(GoogleLinkFailure::BrowserFailed(error));
        }
        let mut state = self.state.lock().expect("no thread panicked with it");
        state.sign_in = Some(SignIn {
            number,
            wait,
            verifier: pkce.verifier,
            redirect_uri,
        });
        state.google.link = GoogleLink::SigningIn;
        Ok(())
    }

    /// Takes the end of the sign-in `number`, when it is the one open: exchanges the code for the
    /// tokens and keeps them for the Gmail address in the settings, or reports why not.
    fn finish_sign_in(&self, number: u64, end: SignInEnd) {
        let sign_in = {
            let mut state = self.state.lock().expect("no thread panicked with it");
            if state
                .sign_in
                .as_ref()
                .is_none_or(|sign_in| sign_in.number != number)
            {
                return;
            }
            state.sign_in.take().expect("the sign-in is open")
        };
        let SignIn {
            wait,
            verifier,
            redirect_uri,
            ..
        } = sign_in;
        wait.stop();
        let linked = match end {
            SignInEnd::Denied { error, .. } if error == "access_denied" => {
                Err(GoogleLinkFailure::Cancelled)
            }
            SignInEnd::Denied { error, description } => {
                Err(GoogleLinkFailure::SignInFailed(if description.is_empty() {
                    error
                } else {
                    format!("{error}: {description}")
                }))
            }
            SignInEnd::Code(code) => self.exchange(&code, &verifier, &redirect_uri),
        };
        match linked {
            Ok(()) => self.report(),
            Err(failure) => self.fail_link(failure),
        }
    }

    fn exchange(
        &self,
        code: &Secret,
        verifier: &str,
        redirect_uri: &str,
    ) -> Result<(), GoogleLinkFailure> {
        let gmail_address = self.gmail_address();
        if gmail_address.is_empty() {
            return Err(GoogleLinkFailure::NoGmailAddress);
        }
        let deadline = Instant::now() + OTP_VALIDITY;
        let form = oauth::exchange_form(&CLIENT, code, verifier, redirect_uri);
        let reply = self
            .post_form(oauth::TOKEN_URL, &form, deadline)
            .map_err(GoogleLinkFailure::Google)?;
        let grant = oauth::token_response(reply.status, &reply.body).map_err(|error| {
            GoogleLinkFailure::Google(rules::exchange_failure(reply.status, error))
        })?;
        let kept = self.keep_grant(&gmail_address, &grant, deadline);
        if kept.is_err() {
            self.revoke(grant.refresh_token.as_ref().unwrap_or(&grant.access_token));
        }
        kept
    }

    /// Keeps the refresh token of `grant` for `gmail_address` once it is known to read and move
    /// the messages of that account.
    fn keep_grant(
        &self,
        gmail_address: &str,
        grant: &Grant,
        deadline: Instant,
    ) -> Result<(), GoogleLinkFailure> {
        let Some(refresh_token) = &grant.refresh_token else {
            return Err(GoogleLinkFailure::NoRefreshToken);
        };
        if !oauth::grants_gmail(&grant.scope) {
            return Err(GoogleLinkFailure::MissingGrant);
        }
        let reply = self
            .gmail_request(&gmail_api::profile(), &grant.access_token, deadline)
            .map_err(GoogleLinkFailure::Google)?;
        let profile = gmail_api::profile_response(reply.status, &reply.body).map_err(|error| {
            GoogleLinkFailure::Google(
                rules::api_failure(reply.status, error, true)
                    .expect("a token just given is not refreshed"),
            )
        })?;
        if profile.email_address.to_lowercase() != gmail_address.to_lowercase() {
            return Err(GoogleLinkFailure::OtherAccount {
                signed_in: profile.email_address,
            });
        }
        let item = rules::google_token_item(gmail_address).expect("the address is set");
        Self::write_secret(&item, refresh_token).map_err(GoogleLinkFailure::StoreFailed)?;
        let mut state = self.state.lock().expect("no thread panicked with it");
        state.access_token = Some(AccessToken {
            gmail_address: gmail_address.to_owned(),
            token: grant.access_token.clone(),
            expires_at: Instant::now() + grant.expires_in,
        });
        state.bookmark = None;
        state.google.link = GoogleLink::Linked;
        state.google.otp_preparation_failure = None;
        Ok(())
    }

    fn fail_link(&self, failure: GoogleLinkFailure) {
        LogManager::record_app(
            None,
            LogLevel::Error,
            &format!("the Google account could not be linked: {failure:?}"),
        );
        self.token_kept(&self.gmail_address());
        self.state
            .lock()
            .expect("no thread panicked with it")
            .google
            .last_failure = Some(failure);
        self.report();
    }

    /// Gives up the sign-in open in the browser, if any.
    fn end_sign_in(&self) {
        let sign_in = self
            .state
            .lock()
            .expect("no thread panicked with it")
            .sign_in
            .take();
        let Some(sign_in) = sign_in else {
            return;
        };
        sign_in.wait.stop();
        self.token_kept(&self.gmail_address());
        self.report();
    }

    /// Removes the Google account's token from the secret store of the OS, then asks Google to
    /// stop taking it.
    fn unlink_google_account(&self) {
        self.end_sign_in();
        let Some(item) = rules::google_token_item(&self.gmail_address()) else {
            return;
        };
        let token = Self::read_secret(&item).unwrap_or_else(|error| {
            LogManager::record_app(
                None,
                LogLevel::Error,
                &format!(
                    "the Google token could not be read to unlink it: {}",
                    os_error_text(&error)
                ),
            );
            None
        });
        if let Err(error) = Self::delete_secret(&item) {
            LogManager::record_app(
                None,
                LogLevel::Error,
                &format!(
                    "the Google token could not be removed: {}",
                    os_error_text(&error)
                ),
            );
            self.state
                .lock()
                .expect("no thread panicked with it")
                .google
                .last_failure = Some(GoogleLinkFailure::UnlinkFailed(error));
            return self.report();
        }
        {
            let mut state = self.state.lock().expect("no thread panicked with it");
            state.access_token = None;
            state.bookmark = None;
            state.google.link = GoogleLink::NotLinked;
            state.google.last_failure = None;
            state.google.otp_preparation_failure = None;
        }
        self.report();
        if let Some(token) = token {
            self.revoke(&token);
        }
    }

    /// Reads the profile of the linked mailbox and reports how it went.
    fn test_gmail(&self) {
        let gmail_address = self.gmail_address();
        let outcome = if gmail_address.is_empty() {
            GmailTestOutcome::NoGmailAddress
        } else if CLIENT.id.is_empty() {
            GmailTestOutcome::NoClient
        } else if !self.token_kept(&gmail_address) {
            GmailTestOutcome::NotLinked
        } else {
            match self.call(
                &gmail_address,
                &gmail_api::profile(),
                gmail_api::profile_response,
                Instant::now() + OTP_VALIDITY,
            ) {
                Ok((profile, _)) => {
                    self.state
                        .lock()
                        .expect("no thread panicked with it")
                        .google
                        .otp_preparation_failure = None;
                    GmailTestOutcome::Reached {
                        address: profile.email_address,
                    }
                }
                Err(Failure::NotLinked) => GmailTestOutcome::NotLinked,
                Err(Failure::Google(failure)) => {
                    if matches!(
                        failure,
                        GoogleFailure::ClientRefused(_) | GoogleFailure::ApiRefused(_)
                    ) {
                        self.state
                            .lock()
                            .expect("no thread panicked with it")
                            .google
                            .otp_preparation_failure = Some(failure.clone());
                    }
                    GmailTestOutcome::Failed(failure)
                }
            }
        };
        self.report();
        self.service.push(ServiceMessage::GmailTested(outcome));
    }

    /// Reports the VPN account once the OTP mail can be looked for from where the mailbox is
    /// now; otherwise reports what the accounts lack, by what the secret store of the OS keeps
    /// at that time.
    fn give_vpn_account(&self) {
        let accounts = self
            .state
            .lock()
            .expect("no thread panicked with it")
            .accounts
            .clone();
        let Some(accounts) = accounts else {
            return self.reply_state();
        };
        let item = rules::vpn_password_item(&accounts.username, &accounts.host);
        let password_kept = item.as_ref().is_some_and(Self::is_kept);
        let token_kept = self.token_kept(&accounts.gmail_address);
        let complete = {
            let mut state = self.state.lock().expect("no thread panicked with it");
            state.vpn.password_kept = password_kept;
            rules::accounts_complete(&state.vpn, &state.google, token_kept)
        };
        let Some(item) = item.filter(|_| complete) else {
            return self.reply_state();
        };
        let password = match Self::read_secret(&item) {
            Ok(Some(password)) => password,
            read => {
                if let Err(error) = read {
                    LogManager::record_app(
                        None,
                        LogLevel::Error,
                        &format!(
                            "the VPN password could not be read: {}",
                            os_error_text(&error)
                        ),
                    );
                }
                self.state
                    .lock()
                    .expect("no thread panicked with it")
                    .vpn
                    .password_kept = false;
                return self.reply_state();
            }
        };
        match self.bookmark(&accounts.gmail_address, Instant::now() + OTP_VALIDITY) {
            Ok(bookmark) => {
                let mut state = self.state.lock().expect("no thread panicked with it");
                state.bookmark = Some(bookmark);
                state.google.otp_preparation_failure = None;
            }
            Err(Failure::NotLinked) => return self.reply_state(),
            Err(Failure::Google(failure)) => {
                LogManager::record_app(
                    None,
                    LogLevel::Error,
                    &format!(
                        "the mailbox could not be got ready for the OTP: {}",
                        google_failure_text(&failure)
                    ),
                );
                if !matches!(failure, GoogleFailure::TokenInvalid(_)) {
                    self.state
                        .lock()
                        .expect("no thread panicked with it")
                        .google
                        .otp_preparation_failure = Some(failure);
                }
                return self.reply_state();
            }
        }
        self.report();
        self.service
            .push(ServiceMessage::VpnAccountReady(VpnAccount {
                username: accounts.username,
                password,
            }));
    }

    /// Where the mailbox of `gmail_address` is now, with the clock Google gives.
    fn bookmark(&self, gmail_address: &str, deadline: Instant) -> Result<Bookmark, Failure> {
        let (profile, reply) = self.call(
            gmail_address,
            &gmail_api::profile(),
            gmail_api::profile_response,
            deadline,
        )?;
        let Some(google) = reply.date else {
            return Err(Failure::Google(GoogleFailure::Failed(GoogleError {
                status: reply.status,
                text: "an answer without a usable Date header".into(),
            })));
        };
        Ok(Bookmark {
            gmail_address: gmail_address.to_owned(),
            history_id: profile.history_id,
            clocks: Clocks {
                device: reply.received_at,
                google,
            },
        })
    }

    /// Starts waiting for the OTP mail of `need`, in place of a wait going on, from the bookmark
    /// of the Gmail address in the settings.
    fn fetch_otp(&self, need: &OtpNeed) {
        let gmail_address = self.gmail_address();
        let valid_for = (need.asked_at + OTP_VALIDITY)
            .duration_since(SystemTime::now())
            .unwrap_or_default();
        let now = Instant::now();
        let mut state = self.state.lock().expect("no thread panicked with it");
        let mailbox = state
            .bookmark
            .as_ref()
            .filter(|bookmark| bookmark.gmail_address == gmail_address)
            .map(|bookmark| Mailbox::new(bookmark, need.asked_at));
        state.otp = Some(OtpWait {
            session: need.session,
            asked_at: need.asked_at,
            gmail_address,
            deadline: now + valid_for,
            next_check: now,
            checks: 0,
            mailbox,
            last_failure: None,
        });
    }

    fn cancel_otp(&self) {
        self.state.lock().expect("no thread panicked with it").otp = None;
    }

    /// Checks the mailbox once for the OTP waited for, and reports the OTP when found. Once the
    /// OTP is no longer valid, or Google refuses, reports why there is none.
    fn check_mail(&self) {
        let Some(mut wait) = self
            .state
            .lock()
            .expect("no thread panicked with it")
            .otp
            .take()
        else {
            return;
        };
        let started = Instant::now();
        if started >= wait.deadline {
            return self.end_otp_wait(&wait);
        }
        wait.checks += 1;
        match self.read_mailbox(&mut wait) {
            Ok(()) => {
                wait.last_failure = None;
                let mailbox = wait.mailbox.as_ref().expect("the mailbox was read");
                if let Some(found) = otp_mail::select(&mailbox.messages, mailbox.earliest) {
                    return self.deliver_otp(&wait, found);
                }
            }
            Err(Failure::NotLinked) => {
                return self.fail_otp(&wait, OtpFailureReason::NotLinked);
            }
            Err(Failure::Google(failure)) if rules::ends_otp_wait(&failure) => {
                return self.fail_otp(&wait, OtpFailureReason::Google(failure));
            }
            Err(Failure::Google(_))
                if rules::keeps_last_result(wait.checks, Instant::now() < wait.deadline) => {}
            Err(Failure::Google(failure)) => {
                if wait.last_failure.is_none() {
                    LogManager::record_app(
                        Some(wait.session),
                        LogLevel::Info,
                        &format!(
                            "the mailbox could not be checked for the OTP: {}",
                            google_failure_text(&failure)
                        ),
                    );
                }
                wait.last_failure = Some(failure);
            }
        }
        wait.next_check = (started + CHECK_INTERVAL).min(wait.deadline);
        self.state.lock().expect("no thread panicked with it").otp = Some(wait);
    }

    /// Reads what was added to the mailbox since the last check, from the bookmark on.
    fn read_mailbox(&self, wait: &mut OtpWait) -> Result<(), Failure> {
        if wait.mailbox.is_none() {
            let bookmark = self.bookmark(&wait.gmail_address, wait.deadline)?;
            wait.mailbox = Some(Mailbox::new(&bookmark, wait.asked_at));
        }
        let mailbox = wait.mailbox.as_mut().expect("the mailbox has a bookmark");
        let mut page_token = None;
        let mut latest = None;
        loop {
            let request = gmail_api::history(&mailbox.cursor, page_token.as_deref());
            let (page, _) = self.call(
                &wait.gmail_address,
                &request,
                gmail_api::history_response,
                wait.deadline,
            )?;
            for added in page.added {
                if mailbox.seen.contains(&added.id) {
                    continue;
                }
                mailbox.seen.push(added.id.clone());
                if !otp_mail::is_excluded(&added.label_ids) {
                    mailbox.pending.push(added.id);
                }
            }
            latest = page.history_id.or(latest);
            page_token = page.next_page_token;
            if page_token.is_none() {
                break;
            }
        }
        if let Some(latest) = latest {
            mailbox.cursor = latest;
        }
        let pending = std::mem::take(&mut mailbox.pending);
        for (index, id) in pending.iter().enumerate() {
            match self.call(
                &wait.gmail_address,
                &gmail_api::message_metadata(id),
                gmail_api::message_metadata_response,
                wait.deadline,
            ) {
                Ok((message, _)) => mailbox.messages.push(message),
                Err(Failure::Google(GoogleFailure::Failed(GoogleError {
                    status: 404, ..
                }))) => {}
                Err(failure) => {
                    mailbox.pending = pending[index..].to_vec();
                    return Err(failure);
                }
            }
        }
        Ok(())
    }

    /// Reports the OTP found, then moves every OTP mail read since the bookmark to the trash.
    fn deliver_otp(&self, wait: &OtpWait, found: otp_mail::Selection) {
        let found_at = SystemTime::now();
        self.service.push(ServiceMessage::OtpReady(Otp {
            session: wait.session,
            code: found.code,
        }));
        let mailbox = wait.mailbox.as_ref().expect("the mailbox was read");
        LogManager::record_app(
            Some(wait.session),
            LogLevel::Info,
            &rules::timing_line(
                rules::by_google_clock(mailbox.clocks, wait.asked_at),
                found.arrived_at,
                rules::by_google_clock(mailbox.clocks, found_at),
                wait.checks,
            ),
        );
        let deadline = Instant::now() + OTP_VALIDITY;
        for id in otp_mail::candidates(&mailbox.messages) {
            if let Err(Failure::Google(failure)) = self.call(
                &wait.gmail_address,
                &gmail_api::trash(&id),
                gmail_api::trash_response,
                deadline,
            ) {
                LogManager::record_app(
                    Some(wait.session),
                    LogLevel::Error,
                    &format!(
                        "an OTP mail could not be moved to the trash: {}",
                        google_failure_text(&failure)
                    ),
                );
            }
        }
    }

    /// Reports why no OTP was got when its time ran out.
    fn end_otp_wait(&self, wait: &OtpWait) {
        let in_spam = match (&wait.last_failure, &wait.mailbox) {
            (None, Some(mailbox)) => self
                .spam_has_code(&wait.gmail_address, mailbox.earliest)
                .unwrap_or_else(|failure| {
                    if let Failure::Google(failure) = failure {
                        LogManager::record_app(
                            Some(wait.session),
                            LogLevel::Info,
                            &format!(
                                "the spam folder could not be checked: {}",
                                google_failure_text(&failure)
                            ),
                        );
                    }
                    false
                }),
            _ => false,
        };
        self.fail_otp(
            wait,
            rules::otp_end_reason(wait.last_failure.clone(), in_spam),
        );
    }

    /// Whether an OTP mail that arrived no earlier than `earliest` is in the spam folder.
    fn spam_has_code(&self, gmail_address: &str, earliest: SystemTime) -> Result<bool, Failure> {
        let deadline = Instant::now() + OTP_VALIDITY;
        let mut ids = Vec::new();
        let mut page_token = None;
        loop {
            let (list, _) = self.call(
                gmail_address,
                &gmail_api::spam_search(earliest, page_token.as_deref()),
                gmail_api::message_list_response,
                deadline,
            )?;
            ids.extend(list.ids);
            page_token = list.next_page_token;
            if page_token.is_none() {
                break;
            }
        }
        let mut messages = Vec::new();
        for id in ids {
            let (message, _) = self.call(
                gmail_address,
                &gmail_api::message_metadata(&id),
                gmail_api::message_metadata_response,
                deadline,
            )?;
            messages.push(message);
        }
        Ok(otp_mail::has_fresh_code(&messages, earliest))
    }

    fn fail_otp(&self, wait: &OtpWait, reason: OtpFailureReason) {
        LogManager::record_app(
            Some(wait.session),
            LogLevel::Error,
            &format!("the OTP could not be got: {reason:?}"),
        );
        self.service
            .push(ServiceMessage::OtpUnavailable(OtpFailure {
                session: wait.session,
                reason,
            }));
    }

    /// Takes in the account settings, and looks in the secret store of the OS for what is kept for
    /// the accounts that changed.
    fn apply_settings(&self, settings: &Settings) {
        let accounts = Accounts {
            username: settings.vpn.username.clone(),
            host: settings.vpn.host.clone(),
            gmail_address: settings.otp.gmail_address.clone(),
        };
        let before = self
            .state
            .lock()
            .expect("no thread panicked with it")
            .accounts
            .replace(accounts.clone());
        if before.as_ref().is_none_or(|before| {
            (&before.username, &before.host) != (&accounts.username, &accounts.host)
        }) {
            let password_kept = rules::vpn_password_item(&accounts.username, &accounts.host)
                .is_some_and(|item| Self::is_kept(&item));
            let mut state = self.state.lock().expect("no thread panicked with it");
            state.vpn.username_missing = accounts.username.is_empty();
            state.vpn.password_kept = password_kept;
        }
        if before
            .as_ref()
            .is_none_or(|before| before.gmail_address != accounts.gmail_address)
        {
            self.token_kept(&accounts.gmail_address);
            let mut state = self.state.lock().expect("no thread panicked with it");
            state.google.gmail_address_missing = accounts.gmail_address.is_empty();
            state.access_token = None;
            state.bookmark = None;
            state.google.otp_preparation_failure = None;
        }
        self.report();
    }

    /// Whether a Google token is kept for `gmail_address`, the one in the settings, as far as the
    /// app can use it. The link follows it unless a sign-in is open.
    fn token_kept(&self, gmail_address: &str) -> bool {
        let kept = !CLIENT.id.is_empty()
            && rules::google_token_item(gmail_address).is_some_and(|item| Self::is_kept(&item));
        let mut state = self.state.lock().expect("no thread panicked with it");
        if state.sign_in.is_none() {
            state.google.link = if kept {
                GoogleLink::Linked
            } else {
                GoogleLink::NotLinked
            };
        }
        kept
    }

    /// Whether a value is kept as `item`; one that cannot be looked up counts as not kept.
    fn is_kept(item: &rules::SecretItem) -> bool {
        Self::has_secret(item).unwrap_or_else(|error| {
            LogManager::record_app(
                None,
                LogLevel::Error,
                &format!(
                    "the secret store could not be looked in for {}: {}",
                    item.service,
                    os_error_text(&error)
                ),
            );
            false
        })
    }

    fn gmail_address(&self) -> String {
        self.state
            .lock()
            .expect("no thread panicked with it")
            .accounts
            .as_ref()
            .map_or_else(String::new, |accounts| accounts.gmail_address.clone())
    }

    /// Makes the Gmail API request with an access token of `gmail_address`, refreshing it once
    /// when the API does not take it.
    fn call<T>(
        &self,
        gmail_address: &str,
        request: &gmail_api::Request,
        read: impl Fn(u16, &[u8]) -> Result<T, ApiError>,
        deadline: Instant,
    ) -> Result<(T, Reply), Failure> {
        loop {
            let (token, fresh) = self.access_token(gmail_address, deadline)?;
            let reply = self.gmail_request(request, &token, deadline)?;
            match read(reply.status, &reply.body) {
                Ok(value) => return Ok((value, reply)),
                Err(error) => match rules::api_failure(reply.status, error, fresh) {
                    None => {
                        self.state
                            .lock()
                            .expect("no thread panicked with it")
                            .access_token = None;
                    }
                    Some(failure) => return Err(Failure::Google(failure)),
                },
            }
        }
    }

    /// An access token of `gmail_address`, and whether it was just refreshed. A token that
    /// expires soon is refreshed. A refresh token Google no longer takes is removed, which ends
    /// the link.
    fn access_token(
        &self,
        gmail_address: &str,
        deadline: Instant,
    ) -> Result<(Secret, bool), Failure> {
        if let Some(token) = &self
            .state
            .lock()
            .expect("no thread panicked with it")
            .access_token
            && token.gmail_address == gmail_address
            && token.expires_at > Instant::now() + TOKEN_MARGIN
        {
            return Ok((token.token.clone(), false));
        }
        let Some(item) = rules::google_token_item(gmail_address) else {
            return Err(Failure::NotLinked);
        };
        let refresh_token = match Self::read_secret(&item) {
            Ok(Some(token)) => token,
            read => {
                if let Err(error) = read {
                    LogManager::record_app(
                        None,
                        LogLevel::Error,
                        &format!(
                            "the Google token could not be read: {}",
                            os_error_text(&error)
                        ),
                    );
                }
                self.lose_link(gmail_address, None);
                return Err(Failure::NotLinked);
            }
        };
        let reply = self.post_form(
            oauth::TOKEN_URL,
            &oauth::refresh_form(&CLIENT, &refresh_token),
            deadline,
        )?;
        match oauth::token_response(reply.status, &reply.body) {
            Ok(grant) => {
                self.state
                    .lock()
                    .expect("no thread panicked with it")
                    .access_token = Some(AccessToken {
                    gmail_address: gmail_address.to_owned(),
                    token: grant.access_token.clone(),
                    expires_at: Instant::now() + grant.expires_in,
                });
                Ok((grant.access_token, true))
            }
            Err(error) => {
                let failure = rules::refresh_failure(reply.status, error);
                if let GoogleFailure::TokenInvalid(_) = &failure {
                    LogManager::record_app(
                        None,
                        LogLevel::Error,
                        &format!(
                            "the Google account was unlinked: {}",
                            google_failure_text(&failure)
                        ),
                    );
                    if let Err(error) = Self::delete_secret(&item) {
                        LogManager::record_app(
                            None,
                            LogLevel::Error,
                            &format!(
                                "the Google token could not be removed: {}",
                                os_error_text(&error)
                            ),
                        );
                    }
                    self.lose_link(
                        gmail_address,
                        Some(GoogleLinkFailure::Google(failure.clone())),
                    );
                }
                Err(Failure::Google(failure))
            }
        }
    }

    /// Takes the Google account of `gmail_address` as no longer linked, when it is the one in
    /// the settings, with why the link ended.
    fn lose_link(&self, gmail_address: &str, why: Option<GoogleLinkFailure>) {
        {
            let mut state = self.state.lock().expect("no thread panicked with it");
            state.access_token = None;
            state.bookmark = None;
            if state
                .accounts
                .as_ref()
                .is_none_or(|accounts| accounts.gmail_address != gmail_address)
            {
                return;
            }
            if state.sign_in.is_none() {
                state.google.link = GoogleLink::NotLinked;
            }
            state.google.otp_preparation_failure = None;
            if why.is_some() {
                state.google.last_failure = why;
            }
        }
        self.report();
    }

    /// Asks Google to stop taking `token`; a failure is only recorded.
    fn revoke(&self, token: &Secret) {
        let revoked = self.post_form(
            oauth::REVOKE_URL,
            &oauth::revoke_form(token),
            Instant::now() + OTP_VALIDITY,
        );
        let failure = match revoked {
            Ok(reply) if reply.status == 200 => return,
            Ok(reply) => format!("HTTP {}", reply.status),
            Err(failure) => google_failure_text(&failure),
        };
        LogManager::record_app(
            None,
            LogLevel::Error,
            &format!("Google could not be asked to revoke the token: {failure}"),
        );
    }

    fn post_form(
        &self,
        url: &str,
        form: &[(&'static str, String)],
        deadline: Instant,
    ) -> Result<Reply, GoogleFailure> {
        send(self.http().post(url).form(form), deadline)
    }

    fn gmail_request(
        &self,
        request: &gmail_api::Request,
        token: &Secret,
        deadline: Instant,
    ) -> Result<Reply, GoogleFailure> {
        let builder = match request.method {
            gmail_api::Method::Get => self.http().get(&request.url),
            gmail_api::Method::Post => self
                .http()
                .post(&request.url)
                .header(reqwest::header::CONTENT_LENGTH, "0"),
        };
        send(
            builder.query(&request.query).bearer_auth(token.expose()),
            deadline,
        )
    }

    fn http(&self) -> &Client {
        self.http.get().expect("init made the HTTPS client")
    }

    /// Reports the state of the accounts when it changed.
    fn report(&self) {
        let mut state = self.state.lock().expect("no thread panicked with it");
        let now = AccountState {
            vpn: state.vpn.clone(),
            google: state.google.clone(),
        };
        if state.reported.as_ref() == Some(&now) {
            return;
        }
        state.reported = Some(now.clone());
        drop(state);
        self.service.push(ServiceMessage::AccountStateChanged(now));
    }

    /// Reports the state of the accounts, as the answer to a request for the VPN account.
    fn reply_state(&self) {
        let mut state = self.state.lock().expect("no thread panicked with it");
        let now = AccountState {
            vpn: state.vpn.clone(),
            google: state.google.clone(),
        };
        state.reported = Some(now.clone());
        drop(state);
        self.service.push(ServiceMessage::AccountStateChanged(now));
    }
}

impl Mailbox {
    fn new(bookmark: &Bookmark, asked_at: SystemTime) -> Self {
        Self {
            clocks: bookmark.clocks,
            earliest: rules::earliest_arrival(bookmark.clocks, asked_at),
            cursor: bookmark.history_id.clone(),
            seen: Vec::new(),
            pending: Vec::new(),
            messages: Vec::new(),
        }
    }
}

/// Sends `request`, which may take until `deadline`.
fn send(request: RequestBuilder, deadline: Instant) -> Result<Reply, GoogleFailure> {
    let unreachable = |error: reqwest::Error| {
        let error = error.without_url();
        let mut text = error.to_string();
        let mut source = std::error::Error::source(&error);
        while let Some(cause) = source {
            text = format!("{text}: {cause}");
            source = cause.source();
        }
        GoogleFailure::Unreachable(text)
    };
    let response = request
        .timeout(deadline.saturating_duration_since(Instant::now()))
        .send()
        .map_err(unreachable)?;
    let received_at = SystemTime::now();
    let status = response.status().as_u16();
    let date = response
        .headers()
        .get(reqwest::header::DATE)
        .and_then(|value| value.to_str().ok())
        .and_then(gmail_api::http_date);
    let body = response.bytes().map_err(unreachable)?.to_vec();
    Ok(Reply {
        status,
        received_at,
        date,
        body,
    })
}

fn os_error_text(error: &OsError) -> String {
    match error.code {
        Some(code) => format!("{} (error {code})", error.text),
        None => error.text.clone(),
    }
}

fn google_failure_text(failure: &GoogleFailure) -> String {
    let (what, error) = match failure {
        GoogleFailure::TokenInvalid(error) => ("Google no longer takes the token", error),
        GoogleFailure::ClientRefused(error) => ("Google refused the OAuth client", error),
        GoogleFailure::ApiRefused(error) => ("the Gmail API refused the request", error),
        GoogleFailure::Failed(error) => ("Google failed the request", error),
        GoogleFailure::Unreachable(text) => return format!("Google could not be reached: {text}"),
    };
    format!("{what}: HTTP {} {}", error.status, error.text)
}
