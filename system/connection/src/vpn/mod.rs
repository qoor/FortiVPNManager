mod rules;
mod session;
mod tunnel;

use std::net::Ipv4Addr;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Instant, SystemTime};

use fvm_common_base::protocol::{
    AppQuitResponse, AppResponse, ConnectEnd, ConnectRequest, ConnectResponse, ConnectResult,
    ConnectedTunnel, Credential, DisconnectRequest, DisconnectResponse, EndedBy, LogLevel,
    OtpSubmission, OtpSubmissionResponse, RefreshRequest, RefreshResponse, SessionId,
    SessionListRequest, SessionListResponse, SessionSettings, SessionStage, TunnelProblem,
    TunnelSetupStep,
};
use fvm_system_log::LogManager;
use fvm_system_openconnect::{self as openconnect, Commands};
use fvm_system_protocol::service::{
    AppId, ConnectOutcome, ConnectProgress, RefreshOutcome, Requester, ServiceClient,
    ServiceMessage, SessionEnd, TunnelSetup, TunnelSetupOutcome,
};

use self::rules::{Disconnect, Refused, SetupDone};

/// One piece of work for the VPN connection manager.
pub enum VpnWork {
    /// Open a new session and bring its tunnel up.
    Connect(Requester, ConnectRequest),
    /// Open a new session in place of one that is up.
    Refresh(Requester, RefreshRequest),
    /// End one session.
    Disconnect(Requester, DisconnectRequest),
    /// End every session of the user whose app is quitting.
    DisconnectUser(Requester),
    /// Cancel the connection an app was making when its connection closed.
    CancelConnecting(AppId),
    /// The OTP for the session that is waiting for one.
    SubmitOtp(Requester, OtpSubmission),
    /// What came of applying a session's tunnel settings.
    TunnelSetupDone(TunnelSetupOutcome),
    /// Answer with the user's sessions.
    ListSessions(Requester, SessionListRequest),
    /// Something a session's thread saw, with the session it saw it in.
    Session(SessionId, SessionEvent),
    Stop,
}

/// What a session's thread saw while `OpenConnect` ran.
pub enum SessionEvent {
    /// The gateway's certificate was trusted.
    GatewayConnected,
    OtpPrompted,
    /// The login succeeded.
    Authenticated,
    /// The tunnel device was opened and the gateway gave the tunnel settings, or one of the two
    /// failed.
    TunnelSettingsReady(Result<TunnelSetup, TunnelFailure>),
    /// The gateway's certificate is not among the trusted ones; it is written as `pin-sha256:` and
    /// its base64.
    CertificateRejected(String),
    /// The gateway asked a second time for what it asked before.
    CredentialsAskedAgain(Credential),
    /// The session ended, with the code `OpenConnect` ended it with.
    Ended(i32),
}

/// Why a session's tunnel cannot be set up.
pub enum TunnelFailure {
    /// The tunnel device could not be opened.
    Device,
    /// The tunnel settings the gateway gave cannot be used.
    Settings(TunnelProblem),
}

/// The Helper's VPN sessions: opening them, replacing them and ending them.
pub struct VpnConnectionManager {
    service: ServiceClient,
    queue: Sender<VpnWork>,
    work: Mutex<Receiver<VpnWork>>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The active sessions, oldest first.
    sessions: Vec<Session>,
    /// The tunnel settings asked to be applied whose outcome has not arrived.
    setups: Vec<Setup>,
    /// The last session opened.
    last: Option<SessionId>,
}

/// Tunnel settings asked to be applied for a session, with the session it replaces, until the
/// outcome arrives.
struct Setup {
    session: SessionId,
    replacing: Option<SessionId>,
}

/// An active session: from the request that opened it until its end is reported.
struct Session {
    id: SessionId,
    user: u32,
    /// The app that asked for it.
    app: AppId,
    /// The session it takes the place of, when a refresh request opened it.
    replacing: Option<SessionId>,
    stage: SessionStage,
    otp: Otp,
    /// The device's address in the tunnel, once the tunnel settings were asked to be applied.
    tunnel_address: Option<Ipv4Addr>,
    /// The tunnel, once the session is connected.
    tunnel: Option<ConnectedTunnel>,
    /// How the session was asked to stop, once it was.
    stop: Option<Stop>,
    facts: Facts,
    commands: Commands,
    /// Where the session's thread takes the OTP from; none ends its wait.
    otp_sender: Sender<Option<String>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Otp {
    NotAsked,
    Waiting,
    Given,
}

struct Stop {
    by: EndedBy,
    /// When the session is left running if it has not ended.
    deadline: Instant,
}

/// The problems the Helper saw in a session.
#[derive(Default)]
struct Facts {
    asked_again: Option<Credential>,
    rejected_certificate: Option<String>,
    device_failed: bool,
    tunnel_problem: Option<TunnelProblem>,
    setup_failure: Option<TunnelSetupStep>,
}

/// Whether the manager goes on taking work.
#[derive(PartialEq, Eq)]
enum Flow {
    Continue,
    Stop,
}

impl VpnConnectionManager {
    /// Creates the manager with the client it tells the main service through.
    #[must_use]
    pub fn new(service: ServiceClient) -> Self {
        let (queue, work) = mpsc::channel();
        Self {
            service,
            queue,
            work: Mutex::new(work),
            state: Mutex::new(State::default()),
        }
    }

    /// Makes `OpenConnect` ready for sessions. When the Wintun driver's library cannot be kept
    /// loaded, the manager still runs.
    ///
    /// # Panics
    ///
    /// Panics if `OpenConnect` cannot be made ready, or the library cannot be kept loaded and the
    /// logs were not made ready.
    pub fn init(&self) {
        if let Err(error) = openconnect::init() {
            log(
                None,
                LogLevel::Error,
                &format!("the Wintun driver's library cannot be kept loaded: {error}"),
            );
        }
    }

    /// Puts one piece of work into the manager's queue.
    ///
    /// # Panics
    ///
    /// Panics if the other end of the queue is gone, which the manager holds.
    pub fn push(&self, work: VpnWork) {
        self.queue
            .send(work)
            .expect("the manager holds the other end of its queue");
    }

    /// Takes the manager's work one at a time until it is told to stop, then stops every session.
    ///
    /// # Panics
    ///
    /// Panics if the logs were not made ready, or a session's thread cannot be started.
    pub fn run(&self) {
        while self.take(self.next_work()) == Flow::Continue {}
        self.stop();
    }

    /// Waits for the next work. A session that does not end in time after it was asked to stop is
    /// left running meanwhile.
    fn next_work(&self) -> VpnWork {
        let work = self.work.lock().expect("no thread panicked with it");
        loop {
            let Some(deadline) = rules::next_deadline(&self.state().sessions) else {
                return work
                    .recv()
                    .expect("the manager holds the other end of its queue");
            };
            match work.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Err(RecvTimeoutError::Timeout) => self.leave_overdue(Instant::now()),
                received => {
                    return received.expect("the manager holds the other end of its queue");
                }
            }
        }
    }

    fn take(&self, work: VpnWork) -> Flow {
        match work {
            VpnWork::Connect(requester, request) => return self.connect(requester, request),
            VpnWork::Refresh(requester, request) => return self.refresh(requester, request),
            VpnWork::Disconnect(requester, request) => self.disconnect(requester, &request),
            VpnWork::DisconnectUser(requester) => self.disconnect_user(requester),
            VpnWork::CancelConnecting(app) => self.cancel_connecting(app),
            VpnWork::SubmitOtp(requester, submission) => self.submit_otp(requester, submission),
            VpnWork::TunnelSetupDone(outcome) => self.tunnel_setup_done(&outcome),
            VpnWork::ListSessions(requester, request) => self.list_sessions(requester, &request),
            VpnWork::Session(session, event) => self.session_event(session, event),
            VpnWork::Stop => return Flow::Stop,
        }
        Flow::Continue
    }

    /// Opens a new session and follows it until it is connected or has ended. Meanwhile other work
    /// is taken as always, and a new connect or refresh request is refused, as a session is active.
    fn connect(&self, requester: Requester, request: ConnectRequest) -> Flow {
        let now = SystemTime::now();
        let mut state = self.state();
        if let Err(refused) = rules::connect(&state.sessions, &request.settings) {
            drop(state);
            refuse("connect", &refused);
            let response = ConnectResponse {
                session: None,
                refusal: Some(refused.answer),
            };
            self.reply(requester, AppResponse::Connect(response));
            return Flow::Continue;
        }
        let session = self.open(&mut state, &requester, None, request.settings, now);
        drop(state);
        let response = ConnectResponse {
            session: Some(session),
            refusal: None,
        };
        self.reply(requester, AppResponse::Connect(response));
        self.follow(session)
    }

    /// Opens a new session in place of one that is up, and follows it as a connection. The old
    /// session is asked to stop once the new one's tunnel settings were applied.
    fn refresh(&self, requester: Requester, request: RefreshRequest) -> Flow {
        let now = SystemTime::now();
        let mut state = self.state();
        let taken = rules::refresh(
            &state.sessions,
            requester.user,
            request.replacing,
            &request.settings,
        );
        if let Err(refused) = taken {
            drop(state);
            refuse("refresh", &refused);
            let response = RefreshResponse {
                session: None,
                refusal: Some(refused.answer),
            };
            self.reply(requester, AppResponse::Refresh(response));
            return Flow::Continue;
        }
        let session = self.open(
            &mut state,
            &requester,
            Some(request.replacing),
            request.settings,
            now,
        );
        drop(state);
        let response = RefreshResponse {
            session: Some(session),
            refusal: None,
        };
        self.reply(requester, AppResponse::Refresh(response));
        self.follow(session)
    }

    /// Takes work until `session` is connected or has ended.
    fn follow(&self, session: SessionId) -> Flow {
        while rules::connecting(&self.state().sessions, session) {
            if self.take(self.next_work()) == Flow::Stop {
                return Flow::Stop;
            }
        }
        Flow::Continue
    }

    /// Starts a session on a thread of its own and holds it.
    fn open(
        &self,
        state: &mut State,
        requester: &Requester,
        replacing: Option<SessionId>,
        settings: SessionSettings,
        now: SystemTime,
    ) -> SessionId {
        let id = rules::next_id(state.last, now);
        state.last = Some(id);
        let commands = Commands::new();
        let (otp_sender, otp) = mpsc::channel();
        let queue = self.queue.clone();
        let thread_commands = commands.clone();
        thread::Builder::new()
            .name("fvm-session".to_owned())
            .spawn(move || session::run(id, &settings, &thread_commands, otp, &queue))
            .expect("a session's thread can be started");
        state.sessions.push(Session {
            id,
            user: requester.user,
            app: requester.app,
            replacing,
            stage: SessionStage::Started,
            otp: Otp::NotAsked,
            tunnel_address: None,
            tunnel: None,
            stop: None,
            facts: Facts::default(),
            commands,
            otp_sender,
        });
        id
    }

    /// Asks the session to stop; it ends on its own thread, and its end is reported when it
    /// arrives. The request is answered once the session was asked to stop.
    fn disconnect(&self, requester: Requester, request: &DisconnectRequest) {
        let now = Instant::now();
        let mut state = self.state();
        let refusal = match rules::disconnect(&state.sessions, requester.user, request.session) {
            Ok(Disconnect::Stop) => {
                request_stop(&mut state, request.session, EndedBy::Request, now);
                None
            }
            Ok(Disconnect::AlreadyStopping) => None,
            Err(refused) => {
                refuse("disconnect", &refused);
                Some(refused.answer)
            }
        };
        drop(state);
        self.reply(
            requester,
            AppResponse::Disconnect(DisconnectResponse { refusal }),
        );
    }

    /// Answers that the request was taken, and asks every session the user opened to stop.
    fn disconnect_user(&self, requester: Requester) {
        let now = Instant::now();
        let mut state = self.state();
        for session in rules::user_sessions_to_stop(&state.sessions, requester.user) {
            request_stop(&mut state, session, EndedBy::Request, now);
        }
        drop(state);
        self.reply(requester, AppResponse::Quit(AppQuitResponse {}));
    }

    /// Asks the sessions an app was connecting to stop; its connected sessions stay.
    fn cancel_connecting(&self, app: AppId) {
        let now = Instant::now();
        let mut state = self.state();
        for session in rules::connections_to_cancel(&state.sessions, app) {
            request_stop(&mut state, session, EndedBy::Request, now);
        }
    }

    /// Gives the OTP to the session that waits for it.
    fn submit_otp(&self, requester: Requester, submission: OtpSubmission) {
        let mut state = self.state();
        let taken = rules::submit_otp(
            &state.sessions,
            requester.user,
            submission.session,
            &submission.otp,
        );
        let refusal = match taken {
            Ok(()) => {
                let session = held(&mut state, submission.session);
                session.otp = Otp::Given;
                let _ = session.otp_sender.send(Some(submission.otp));
                None
            }
            Err(refused) => {
                refuse("OTP", &refused);
                Some(refused.answer)
            }
        };
        drop(state);
        self.reply(
            requester,
            AppResponse::SubmitOtp(OtpSubmissionResponse { refusal }),
        );
    }

    /// Takes what came of applying a session's tunnel settings: the session is connected or
    /// stopped, and the session it replaces is stopped when the settings were applied.
    fn tunnel_setup_done(&self, outcome: &TunnelSetupOutcome) {
        let now = SystemTime::now();
        let stopped_at = Instant::now();
        let mut state = self.state();
        let decided = rules::setup_done(&state.sessions, &state.setups, outcome);
        state
            .setups
            .retain(|setup| setup.session != outcome.session);
        match decided {
            SetupDone::NotWaiting { stop } => {
                log(
                    Some(outcome.session),
                    LogLevel::Info,
                    "the outcome of applying the tunnel settings arrived for a session that no \
                     longer waits for it",
                );
                if let Some(replaced) = stop {
                    log(
                        Some(replaced),
                        LogLevel::Error,
                        &format!(
                            "the tunnel settings of session {} took the routes of the session",
                            outcome.session
                        ),
                    );
                    request_stop(&mut state, replaced, EndedBy::Helper, stopped_at);
                }
            }
            SetupDone::Connected { stop } => {
                let session = held(&mut state, outcome.session);
                session.tunnel = rules::connected_tunnel(session, now);
                session.stage = SessionStage::Connected;
                let result = ConnectResult {
                    outcome: ConnectEnd::Connected,
                    tunnel: session.tunnel,
                };
                self.report_result(session, result);
                if let Some(replaced) = stop {
                    request_stop(&mut state, replaced, EndedBy::Request, stopped_at);
                }
            }
            SetupDone::Failed => {
                let session = held(&mut state, outcome.session);
                session.facts.setup_failure = outcome.failure.as_ref().map(|failure| failure.step);
                request_stop(&mut state, outcome.session, EndedBy::Helper, stopped_at);
            }
        }
    }

    /// Answers with the sessions the user has, so that the user's app can take them over.
    fn list_sessions(&self, requester: Requester, _request: &SessionListRequest) {
        let sessions = rules::listed(&self.state().sessions, requester.user);
        self.reply(
            requester,
            AppResponse::ListSessions(SessionListResponse { sessions }),
        );
    }

    /// Takes what a session's thread saw. What arrives from a session no longer held, one left
    /// running, is not taken.
    fn session_event(&self, id: SessionId, event: SessionEvent) {
        let now = Instant::now();
        let mut state = self.state();
        if !state.sessions.iter().any(|session| session.id == id) {
            return;
        }
        match event {
            SessionEvent::GatewayConnected => {
                self.advance(&mut state, id, SessionStage::GatewayConnected);
            }
            SessionEvent::OtpPrompted => {
                held(&mut state, id).otp = Otp::Waiting;
                self.advance(&mut state, id, SessionStage::OtpPrompted);
            }
            SessionEvent::Authenticated => {
                self.advance(&mut state, id, SessionStage::Authenticated);
            }
            SessionEvent::CertificateRejected(certificate) => {
                log(
                    Some(id),
                    LogLevel::Error,
                    &format!("the gateway's certificate {certificate} is not a trusted one"),
                );
                held(&mut state, id).facts.rejected_certificate = Some(certificate);
            }
            SessionEvent::CredentialsAskedAgain(credential) => {
                let asked = match credential {
                    Credential::Password => "the password",
                    Credential::Otp => "the OTP",
                };
                log(
                    Some(id),
                    LogLevel::Error,
                    &format!("the gateway asked for {asked} again"),
                );
                held(&mut state, id).facts.asked_again = Some(credential);
            }
            SessionEvent::TunnelSettingsReady(Ok(setup)) => {
                let session = held(&mut state, id);
                if rules::settings_wanted(session) {
                    session.tunnel_address = Some(setup.address);
                    let replacing = session.replacing;
                    state.setups.push(Setup {
                        session: id,
                        replacing,
                    });
                    self.service
                        .push(ServiceMessage::TunnelSetupRequested(setup));
                }
            }
            SessionEvent::TunnelSettingsReady(Err(failure)) => {
                let session = held(&mut state, id);
                match failure {
                    TunnelFailure::Device => session.facts.device_failed = true,
                    TunnelFailure::Settings(problem) => {
                        log(
                            Some(id),
                            LogLevel::Error,
                            &format!(
                                "the tunnel settings the gateway gave cannot be used: {}",
                                problem_text(problem)
                            ),
                        );
                        session.facts.tunnel_problem = Some(problem);
                    }
                }
                if rules::stoppable(session) {
                    request_stop(&mut state, id, EndedBy::Helper, now);
                }
            }
            SessionEvent::Ended(code) => {
                log(
                    Some(id),
                    LogLevel::Info,
                    &format!("the session ended with code {code}"),
                );
                self.end(&mut state, id, Some(code));
            }
        }
    }

    /// Records the stage a session reached and reports it, when it is further than before.
    fn advance(&self, state: &mut State, id: SessionId, reached: SessionStage) {
        let session = held(state, id);
        if rules::advanced(session, reached) {
            session.stage = reached;
            self.service
                .push(ServiceMessage::ConnectProgressed(ConnectProgress {
                    session: id,
                    stage: reached,
                }));
        }
    }

    /// Leaves running the sessions that did not end in time after they were asked to stop, and
    /// reports them as ended.
    fn leave_overdue(&self, now: Instant) {
        let mut state = self.state();
        for id in rules::overdue(&state.sessions, now) {
            let session = held(&mut state, id);
            session.commands.detach();
            let _ = session.otp_sender.send(None);
            log(
                Some(id),
                LogLevel::Error,
                "the session did not end in time after it was asked to stop; it is left running",
            );
            self.end(&mut state, id, None);
        }
    }

    /// Forgets a session and reports its end: first how its connection ended, when it never
    /// connected, then the session's end.
    fn end(&self, state: &mut State, id: SessionId, code: Option<i32>) {
        let index = state
            .sessions
            .iter()
            .position(|session| session.id == id)
            .expect("the session ending is held");
        let session = state.sessions.remove(index);
        if let Some(outcome) = rules::connect_end(&session) {
            let result = ConnectResult {
                outcome,
                tunnel: None,
            };
            self.report_result(&session, result);
        }
        self.service.push(ServiceMessage::SessionEnded(SessionEnd {
            session: id,
            facts: rules::end_facts(&session, code),
        }));
    }

    /// Reports how a connection ended, as the kind of request that opened the session asked.
    fn report_result(&self, session: &Session, result: ConnectResult) {
        let message = match session.replacing {
            Some(replaced) => ServiceMessage::RefreshFinished(RefreshOutcome {
                session: session.id,
                replaced,
                result,
            }),
            None => ServiceMessage::ConnectFinished(ConnectOutcome {
                session: session.id,
                result,
            }),
        };
        self.service.push(message);
    }

    /// Asks every session to stop and waits for each to end, or to be left running. Requests that
    /// arrive meanwhile are not taken.
    fn stop(&self) {
        let now = Instant::now();
        let mut state = self.state();
        for session in rules::all_to_stop(&state.sessions) {
            request_stop(&mut state, session, EndedBy::Request, now);
        }
        drop(state);
        while !self.state().sessions.is_empty() {
            if let VpnWork::Session(session, event) = self.next_work() {
                self.session_event(session, event);
            }
        }
    }

    fn reply(&self, requester: Requester, response: AppResponse) {
        self.service
            .push(ServiceMessage::Replied(requester, response));
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("no thread panicked with it")
    }
}

/// Asks a session to stop: its thread is told, and a wait for the OTP ends.
fn request_stop(state: &mut State, id: SessionId, by: EndedBy, now: Instant) {
    let session = held(state, id);
    session.stop = Some(Stop {
        by,
        deadline: rules::stop_deadline(now),
    });
    session.commands.cancel();
    let _ = session.otp_sender.send(None);
    log(Some(id), LogLevel::Info, "the session is asked to stop");
}

fn held(state: &mut State, id: SessionId) -> &mut Session {
    state
        .sessions
        .iter_mut()
        .find(|session| session.id == id)
        .expect("the session is held")
}

fn refuse(request: &str, refused: &Refused) {
    log(
        None,
        LogLevel::Error,
        &format!("a {request} request is refused: {}", refused.why),
    );
}

fn problem_text(problem: TunnelProblem) -> &'static str {
    match problem {
        TunnelProblem::Address => "the tunnel address",
        TunnelProblem::Netmask => "the netmask",
        TunnelProblem::Mtu => "the MTU",
        TunnelProblem::Network => "a network of the tunnel",
        TunnelProblem::FullTunnel => "the tunnel takes all traffic",
        TunnelProblem::Gateway => "the gateway's address",
        TunnelProblem::ExcludedNetworks => "the gateway excluded networks from the tunnel",
        TunnelProblem::GatewayInTunnel => "the tunnel takes the VPN server's address",
    }
}

fn log(session: Option<SessionId>, level: LogLevel, text: &str) {
    LogManager::record_helper(session, level, text);
}
