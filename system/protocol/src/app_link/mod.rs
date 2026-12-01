use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use fvm_common_base::constants::{HELPER_CONNECTION_NAME, MAX_MESSAGE_BYTES, VERSION};
use fvm_common_base::protocol::channel::{AppMessage, HelperMessage};
use fvm_common_base::protocol::encoding::{decode, encode};
use fvm_common_base::protocol::negotiation::{
    NegotiationRequest, NegotiationResponse, PROTOCOL_VERSION,
};
use fvm_common_base::protocol::{
    AppRequest, AppResponse, ChannelMessage, HelperStopping, LogLevel, LogLine, StateChange,
    UpdateInstallResponse, UpdatePrepareResponse, UpdateRefusal, UpdateRefusalReason,
};
use fvm_common_os_api::connection::{Connection, Listener};
use fvm_system_log::LogManager;

use crate::service::{AppId, Requester, ServiceClient, ServiceMessage};

/// One piece of work for the app link manager.
pub enum AppLinkWork {
    /// Send the answer to an app's request.
    Respond(Requester, AppResponse),
    /// Send a state change to the connected apps.
    Propagate(StateChange),
    /// Send a recorded line to the connected apps.
    Log(LogLine),
    /// Something the channel reader saw.
    Channel(ChannelEvent),
    Stop,
}

/// What the channel reader saw on the OS connection.
pub enum ChannelEvent {
    /// An app connected and negotiated: its connection and the user it runs as.
    AppConnected(AppId, Arc<Connection>, u32),
    MessageArrived(AppId, ChannelMessage),
    AppDisconnected(AppId),
}

struct App {
    connection: Arc<Connection>,
    user: u32,
    /// Whether a request of the app to prepare or install an update has not been answered yet.
    update_pending: bool,
}

/// The Helper's end of the channels between the apps and the Helper.
pub struct AppLinkManager {
    service: ServiceClient,
    queue: Sender<AppLinkWork>,
    work: Mutex<Receiver<AppLinkWork>>,
    listener: Mutex<Option<Listener>>,
    apps: Mutex<HashMap<AppId, App>>,
}

impl AppLinkManager {
    /// Creates the manager with the client it tells the main service through.
    #[must_use]
    pub fn new(service: ServiceClient) -> Self {
        let (queue, work) = mpsc::channel();
        Self {
            service,
            queue,
            work: Mutex::new(work),
            listener: Mutex::new(None),
            apps: Mutex::new(HashMap::new()),
        }
    }

    /// Makes what the manager needs before it can run: the place the apps connect to. An app that
    /// connects before the manager runs waits there until it does.
    ///
    /// # Panics
    ///
    /// Panics if the place the apps connect to cannot be opened.
    pub fn init(&self) {
        let listener = Listener::open(HELPER_CONNECTION_NAME, MAX_MESSAGE_BYTES)
            .expect("the place the apps connect to can be opened");
        *self.listener.lock().expect("no thread panicked with it") = Some(listener);
    }

    /// Puts one piece of work into the manager's queue.
    ///
    /// # Panics
    ///
    /// Panics if the other end of the queue is gone, which the manager holds.
    pub fn push(&self, work: AppLinkWork) {
        self.queue
            .send(work)
            .expect("the manager holds the other end of its queue");
    }

    /// Serves the apps and takes the manager's work one at a time until it is told to stop.
    ///
    /// # Panics
    ///
    /// Panics if the manager was not made ready, or the place the apps connect to stops taking
    /// connections.
    pub fn run(&self) {
        self.accept();
        loop {
            match self.next_work() {
                AppLinkWork::Respond(requester, response) => self.respond(&requester, &response),
                AppLinkWork::Propagate(change) => self.propagate(&change),
                AppLinkWork::Log(line) => self.log(&line),
                AppLinkWork::Channel(event) => self.handle(&event),
                AppLinkWork::Stop => break,
            }
        }
        self.stop();
    }

    /// Starts the thread that takes connections; each connection gets a thread that negotiates
    /// with its app and reads what the app sends.
    fn accept(&self) {
        let listener = self
            .listener
            .lock()
            .expect("no thread panicked with it")
            .take()
            .expect("the manager is made ready before it runs");
        let queue = self.queue.clone();
        thread::spawn(move || {
            for app in (0..).map(AppId) {
                let connection = listener
                    .accept()
                    .expect("the place the apps connect to takes connections");
                let queue = queue.clone();
                thread::spawn(move || read(connection, app, &queue));
            }
        });
    }

    fn next_work(&self) -> AppLinkWork {
        self.work
            .lock()
            .expect("no thread panicked with it")
            .recv()
            .expect("the manager holds the other end of its queue")
    }

    fn respond(&self, requester: &Requester, response: &AppResponse) {
        let answer = HelperMessage::encode_response(requester.sequence, response);
        if let Some(app) = self.apps().get_mut(&requester.app) {
            if matches!(
                response,
                AppResponse::PrepareUpdate(_) | AppResponse::InstallUpdate(_)
            ) {
                app.update_pending = false;
            }
            let _ = app.connection.send(&answer);
        }
    }

    fn propagate(&self, change: &StateChange) {
        self.send_to_all(&HelperMessage::encode_state_change(change));
    }

    fn log(&self, line: &LogLine) {
        self.send_to_all(&HelperMessage::encode_log(line));
    }

    fn handle(&self, event: &ChannelEvent) {
        match event {
            ChannelEvent::AppConnected(app, connection, user) => {
                let connected = App {
                    connection: Arc::clone(connection),
                    user: *user,
                    update_pending: false,
                };
                self.apps().insert(*app, connected);
            }
            ChannelEvent::MessageArrived(app, message) => match AppMessage::decode(&message.0) {
                Ok(message) => self.take_request(*app, message),
                Err(_) => LogManager::record_helper(
                    None,
                    LogLevel::Error,
                    &format!("a message from app {} cannot be read", app.0),
                ),
            },
            ChannelEvent::AppDisconnected(app) => {
                self.apps().remove(app);
                self.service.push(ServiceMessage::AppDisconnected(*app));
            }
        }
    }

    /// Hands a request on to the main service. A request to prepare or install an update is
    /// refused while the app's earlier one has not been answered.
    fn take_request(&self, app: AppId, message: AppMessage) {
        let mut apps = self.apps();
        let sender = apps
            .get_mut(&app)
            .expect("a message arrives from an app that is connected");
        if matches!(
            message.request,
            AppRequest::PrepareUpdate(_) | AppRequest::InstallUpdate(_)
        ) {
            if sender.update_pending {
                let answer = pending_answer(&message.request);
                let _ = sender
                    .connection
                    .send(&HelperMessage::encode_response(message.sequence, &answer));
                drop(apps);
                LogManager::record_helper(
                    None,
                    LogLevel::Error,
                    &format!(
                        "an update request of app {} is refused: its earlier one is not answered yet",
                        app.0
                    ),
                );
                return;
            }
            sender.update_pending = true;
        }
        let requester = Requester {
            app,
            user: sender.user,
            sequence: message.sequence,
        };
        drop(apps);
        self.service
            .push(ServiceMessage::AppRequested(requester, message.request));
    }

    /// Tells every connected app that the Helper is stopping, and waits until that has left.
    fn stop(&self) {
        let stopping =
            HelperMessage::encode_state_change(&StateChange::HelperStopping(HelperStopping {}));
        for app in self.apps().values() {
            if app.connection.send(&stopping).is_ok() {
                app.connection.flush();
            }
        }
    }

    fn apps(&self) -> MutexGuard<'_, HashMap<AppId, App>> {
        self.apps.lock().expect("no thread panicked with it")
    }

    fn send_to_all(&self, message: &[u8]) {
        for app in self.apps().values() {
            let _ = app.connection.send(message);
        }
    }
}

/// The answer to a request to prepare or install an update that comes while the app's earlier
/// one has not been answered.
fn pending_answer(request: &AppRequest) -> AppResponse {
    let refusal = Some(UpdateRefusal {
        reason: UpdateRefusalReason::RequestPending,
        file: None,
    });
    if matches!(request, AppRequest::InstallUpdate(_)) {
        AppResponse::InstallUpdate(UpdateInstallResponse {
            installer: None,
            refusal,
        })
    } else {
        AppResponse::PrepareUpdate(UpdatePrepareResponse {
            version: None,
            refusal,
        })
    }
}

/// Negotiates with the app at the other end of `connection`, then hands on what the app sends
/// until it is gone. A connection whose negotiation fails is closed without an answer, and one
/// that cannot be read is closed with an error line.
fn read(connection: Connection, app: AppId, queue: &Sender<AppLinkWork>) {
    let Ok(Some(first)) = connection.receive() else {
        return;
    };
    let Some(answer) = negotiation_answer(&first) else {
        return;
    };
    if connection.send(&answer).is_err() {
        return;
    }
    let Ok(user) = connection.peer_user() else {
        return;
    };
    let connection = Arc::new(connection);
    let report = |event| queue.send(AppLinkWork::Channel(event)).is_ok();
    if !report(ChannelEvent::AppConnected(
        app,
        Arc::clone(&connection),
        user,
    )) {
        return;
    }
    loop {
        match connection.receive() {
            Ok(Some(message)) => {
                if !report(ChannelEvent::MessageArrived(app, ChannelMessage(message))) {
                    return;
                }
            }
            Ok(None) => break,
            Err(error) => {
                LogManager::record_helper(
                    None,
                    LogLevel::Error,
                    &format!("the connection of app {} cannot be read: {error}", app.0),
                );
                break;
            }
        }
    }
    report(ChannelEvent::AppDisconnected(app));
}

/// The Helper's answer to the first message of an app, when that message is a negotiation request
/// that includes the Helper's protocol version.
fn negotiation_answer(first: &[u8]) -> Option<Vec<u8>> {
    let request: NegotiationRequest = decode(first).ok()?;
    request.includes(PROTOCOL_VERSION).then(|| {
        encode(&NegotiationResponse {
            version: PROTOCOL_VERSION,
            helper_version: VERSION.to_owned(),
        })
    })
}

#[cfg(test)]
mod tests;
