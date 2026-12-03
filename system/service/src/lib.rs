mod lifecycle;
pub mod operation_state;
pub mod update;

use std::process;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::{self, JoinHandle};

use fvm_common_base::protocol::{AppRequest, StateChange, VpnChange, VpnStateChange};
use fvm_common_os_api::folders;
use fvm_system_connection::network::{NetworkManager, NetworkWork};
use fvm_system_connection::vpn::{VpnConnectionManager, VpnWork};
use fvm_system_log::LogManager;
use fvm_system_protocol::app_link::{AppLinkManager, AppLinkWork};
use fvm_system_protocol::service::{ExceptionRouteState, Requester, ServiceClient, ServiceMessage};

use self::lifecycle::{Lifecycle, ServiceState};
use self::operation_state::{OperationRecord, OperationStateManager, OperationStateWork};
use self::update::{UpdateManager, UpdateWork};

/// The Helper's main service: it starts the features and passes what one reports to the others.
pub struct VpnHelperService {
    queue: Sender<ServiceMessage>,
    messages: Mutex<Receiver<ServiceMessage>>,
    features: OnceLock<Features>,
}

/// The features, each run on a thread of its own.
struct Features {
    vpn: Arc<VpnConnectionManager>,
    network: Arc<NetworkManager>,
    operation_state: Arc<OperationStateManager>,
    update: Arc<UpdateManager>,
    app_link: Arc<AppLinkManager>,
    threads: Mutex<Threads>,
}

/// The threads the features run on, while they run. The app link manager's starts once everything
/// an earlier Helper left has been reported.
struct Threads {
    vpn: Option<JoinHandle<()>>,
    network: Option<JoinHandle<()>>,
    operation_state: Option<JoinHandle<()>>,
    update: Option<JoinHandle<()>>,
    app_link: Option<JoinHandle<()>>,
}

impl Default for VpnHelperService {
    fn default() -> Self {
        Self::new()
    }
}

impl VpnHelperService {
    /// Creates the main service.
    #[must_use]
    pub fn new() -> Self {
        let (queue, messages) = mpsc::channel();
        Self {
            queue,
            messages: Mutex::new(messages),
            features: OnceLock::new(),
        }
    }

    /// Runs the main service as the Helper's OS service until the Helper is asked to stop. When the
    /// Helper cannot run as the service, the error is printed and the process ends.
    ///
    /// # Panics
    ///
    /// Panics if the stop notice cannot be connected, the main service cannot be made ready or the OS
    /// cannot be told the service's state.
    pub fn run_service(self) {
        let helper = Arc::new(self);
        let entered = Self::enter_service(move || {
            let stopping = Arc::clone(&helper);
            Self::connect_stop_notice(move || {
                Self::report_state(ServiceState::Stopping);
                stopping.push(ServiceMessage::StopRequested);
            });
            Self::report_state(ServiceState::Starting);
            helper.init();
            Self::report_state(ServiceState::Running);
            helper.run();
            Self::report_state(ServiceState::Stopped);
        });
        if let Err(error) = entered {
            eprintln!(
                "FortiVPNManagerHelper cannot run as the FortiVPNManager Helper service: {error}"
            );
            process::exit(1);
        }
    }

    /// Ends the Helper at once so that the OS starts it again.
    pub fn restart_service() -> ! {
        Self::end_process_for_restart()
    }

    /// Puts one message into the main service's queue.
    ///
    /// # Panics
    ///
    /// Panics if the other end of the queue is gone, which the main service holds.
    pub fn push(&self, message: ServiceMessage) {
        self.queue
            .send(message)
            .expect("the main service holds the other end of its queue");
    }

    /// Makes what the Helper needs before it can serve: the logs, whose lines about sessions come
    /// into the queue, and the features, each made ready and run on a thread of its own except the
    /// app link manager. Then asks what an earlier Helper left.
    ///
    /// # Panics
    ///
    /// Panics if the main service was made ready before, a feature panics while it makes itself
    /// ready, or a thread cannot be started.
    pub fn init(&self) {
        LogManager::init(folders::helper_logs());
        LogManager::subscribe(self.queue.clone());
        let client = || ServiceClient::new(self.queue.clone());
        let vpn = Arc::new(VpnConnectionManager::new(client()));
        let network = Arc::new(NetworkManager::new(client()));
        let operation_state = Arc::new(OperationStateManager::new(client()));
        let update = Arc::new(UpdateManager::new(client()));
        let app_link = Arc::new(AppLinkManager::new(client()));
        vpn.init();
        network.init();
        operation_state.init();
        update.init();
        app_link.init();
        let threads = Threads {
            vpn: Some({
                let vpn = Arc::clone(&vpn);
                thread::spawn(move || vpn.run())
            }),
            network: Some({
                let network = Arc::clone(&network);
                thread::spawn(move || network.run())
            }),
            operation_state: Some({
                let operation_state = Arc::clone(&operation_state);
                thread::spawn(move || operation_state.run())
            }),
            update: Some({
                let update = Arc::clone(&update);
                thread::spawn(move || update.run())
            }),
            app_link: None,
        };
        operation_state.push(OperationStateWork::CheckLeftovers);
        let features = Features {
            vpn,
            network,
            operation_state,
            update,
            app_link,
            threads: Mutex::new(threads),
        };
        assert!(
            self.features.set(features).is_ok(),
            "the main service is made ready once"
        );
    }

    /// Passes messages on until the Helper is asked to stop.
    ///
    /// # Panics
    ///
    /// Panics if the main service was not made ready.
    pub fn run(&self) {
        loop {
            match self.next_message() {
                ServiceMessage::StopRequested => break,
                message => self.pass(message),
            }
        }
        self.stop();
    }

    fn next_message(&self) -> ServiceMessage {
        self.messages()
            .recv()
            .expect("the main service holds the other end of its queue")
    }

    /// Turns the message into work for the features it concerns, by its kind alone.
    fn pass(&self, message: ServiceMessage) {
        let features = self.features();
        match message {
            ServiceMessage::AppRequested(requester, request) => {
                features.take_request(requester, request);
            }
            ServiceMessage::AppDisconnected(app) => {
                features.vpn.push(VpnWork::CancelConnecting(app));
            }
            ServiceMessage::Replied(requester, response) => {
                features
                    .app_link
                    .push(AppLinkWork::Respond(requester, response));
            }
            ServiceMessage::LogRecorded(line) => features.app_link.push(AppLinkWork::Log(line)),
            ServiceMessage::ConnectProgressed(progress) => {
                let change = StateChange::Vpn(VpnStateChange {
                    session: progress.session,
                    change: VpnChange::Progressed(progress.stage),
                });
                features.app_link.push(AppLinkWork::Propagate(change));
            }
            ServiceMessage::ConnectFinished(outcome) => {
                let change = StateChange::Vpn(VpnStateChange {
                    session: outcome.session,
                    change: VpnChange::Connected(outcome.result),
                });
                features.app_link.push(AppLinkWork::Propagate(change));
            }
            ServiceMessage::RefreshFinished(outcome) => {
                let change = StateChange::Vpn(VpnStateChange {
                    session: outcome.session,
                    change: VpnChange::Refreshed {
                        replaced: outcome.replaced,
                        result: outcome.result,
                    },
                });
                features.app_link.push(AppLinkWork::Propagate(change));
            }
            ServiceMessage::SessionEnded(end) => {
                let change = StateChange::Vpn(VpnStateChange {
                    session: end.session,
                    change: VpnChange::Ended(end.facts.clone()),
                });
                features.app_link.push(AppLinkWork::Propagate(change));
                features.network.push(NetworkWork::RevertTunnel(end));
            }
            ServiceMessage::TunnelSetupRequested(setup) => {
                features.network.push(NetworkWork::SetUpTunnel(setup));
            }
            ServiceMessage::TunnelSetupDone(outcome) => {
                features.vpn.push(VpnWork::TunnelSetupDone(outcome));
            }
            ServiceMessage::TunnelSettingsApplied(record) => {
                let record = OperationRecord::TunnelSettings(record);
                features
                    .operation_state
                    .push(OperationStateWork::Save(record));
            }
            ServiceMessage::TunnelSettingsReverted(record) => {
                features
                    .operation_state
                    .push(OperationStateWork::Forget(record));
            }
            ServiceMessage::ExceptionRoutesChanged(record) => {
                let record = OperationRecord::ExceptionRoutes(record);
                features
                    .operation_state
                    .push(OperationStateWork::Save(record));
            }
            ServiceMessage::TunnelRouteStateChanged(state) => {
                let change = StateChange::Vpn(VpnStateChange {
                    session: state.session,
                    change: VpnChange::RouteChanged(state.route),
                });
                features.app_link.push(AppLinkWork::Propagate(change));
            }
            ServiceMessage::ExceptionRouteStateChanged(ExceptionRouteState(change)) => {
                let change = StateChange::ExceptionRoute(change);
                features.app_link.push(AppLinkWork::Propagate(change));
            }
            ServiceMessage::LeftoverTunnelSettingsFound(record) => {
                features
                    .network
                    .push(NetworkWork::RevertLeftoverTunnelSettings(record));
            }
            ServiceMessage::LeftoverExceptionRoutesFound(record) => {
                features
                    .network
                    .push(NetworkWork::RemoveLeftoverExceptionRoutes(record));
            }
            ServiceMessage::LeftoverCheckFinished => {
                let app_link = Arc::clone(&features.app_link);
                features.threads().app_link = Some(thread::spawn(move || app_link.run()));
            }
            ServiceMessage::StopRequested => {}
        }
    }

    /// Stops the features one at a time: each is told to stop, its thread is waited for, and what
    /// came meanwhile is passed on before the next.
    fn stop(&self) {
        let features = self.features();
        features.vpn.push(VpnWork::Stop);
        let vpn = features.threads().vpn.take();
        self.wait_for(vpn);
        features.network.push(NetworkWork::Stop);
        let network = features.threads().network.take();
        self.wait_for(network);
        features.operation_state.push(OperationStateWork::Stop);
        let operation_state = features.threads().operation_state.take();
        self.wait_for(operation_state);
        features.update.push(UpdateWork::Stop);
        let update = features.threads().update.take();
        self.wait_for(update);
        let app_link = features.threads().app_link.take();
        if let Some(thread) = app_link {
            features.app_link.push(AppLinkWork::Stop);
            thread
                .join()
                .expect("a feature's thread does not panic: a panic ends the Helper");
        }
    }

    /// Waits for a feature's thread to end, then passes on the messages in the queue.
    fn wait_for(&self, thread: Option<JoinHandle<()>>) {
        thread
            .expect("a feature runs until it is stopped")
            .join()
            .expect("a feature's thread does not panic: a panic ends the Helper");
        loop {
            let message = match self.messages().try_recv() {
                Ok(message) => message,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    unreachable!("the main service holds the other end of its queue")
                }
            };
            self.pass(message);
        }
    }

    fn messages(&self) -> MutexGuard<'_, Receiver<ServiceMessage>> {
        self.messages.lock().expect("no thread panicked with it")
    }

    fn features(&self) -> &Features {
        self.features
            .get()
            .expect("the main service is made ready before it runs")
    }
}

impl Features {
    /// Hands a request to the feature that carries it out. An app that is quitting has its user's
    /// sessions ended and its user's exception routes removed.
    fn take_request(&self, requester: Requester, request: AppRequest) {
        match request {
            AppRequest::Connect(request) => self.vpn.push(VpnWork::Connect(requester, request)),
            AppRequest::Refresh(request) => self.vpn.push(VpnWork::Refresh(requester, request)),
            AppRequest::Disconnect(request) => {
                self.vpn.push(VpnWork::Disconnect(requester, request));
            }
            AppRequest::SubmitOtp(submission) => {
                self.vpn.push(VpnWork::SubmitOtp(requester, submission));
            }
            AppRequest::ListSessions(request) => {
                self.vpn.push(VpnWork::ListSessions(requester, request));
            }
            AppRequest::ReadExceptionRules(request) => {
                self.network
                    .push(NetworkWork::ReadExceptionRules(requester, request));
            }
            AppRequest::WriteExceptionRules(request) => {
                self.network
                    .push(NetworkWork::WriteExceptionRules(requester, request));
            }
            AppRequest::PrepareUpdate(request) => {
                self.update.push(UpdateWork::Prepare(requester, request));
            }
            AppRequest::InstallUpdate(request) => {
                self.update.push(UpdateWork::Install(requester, request));
            }
            AppRequest::ReadPreparedUpdate(request) => {
                self.update
                    .push(UpdateWork::ReadPrepared(requester, request));
            }
            AppRequest::DiscardPreparedUpdate(request) => {
                self.update
                    .push(UpdateWork::DiscardPrepared(requester, request));
            }
            AppRequest::Quit(_) => {
                self.vpn.push(VpnWork::DisconnectUser(requester));
                self.network
                    .push(NetworkWork::ClearExceptionRoutes(requester));
            }
        }
    }

    fn threads(&self) -> MutexGuard<'_, Threads> {
        self.threads.lock().expect("no thread panicked with it")
    }
}
