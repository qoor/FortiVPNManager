mod helper_service;
mod rules;

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use fvm_common_base::constants::{HELPER_CONNECTION_NAME, MAX_MESSAGE_BYTES};
use fvm_common_base::protocol::channel::{AppMessage, HelperMessage};
use fvm_common_base::protocol::encoding::encode;
use fvm_common_base::protocol::{AppRequest, ChannelMessage, LogLevel, RequestKind, StateChange};
use fvm_common_io::Connection;
use fvm_user_log::LogManager;

use self::helper_service::HelperService;
use self::rules::Closing;
use crate::service::{
    HelperServiceFailure, HelperStartFailure, NegotiationFailure, ServiceClient, ServiceMessage,
};

/// One piece of work for the Helper link manager.
pub enum HelperLinkWork {
    /// Start the Helper service when it is not running, and connect to it.
    StartAndConnect,
    /// Send a request to the Helper.
    Send(AppRequest),
    /// What came of having the Helper's service run.
    ServiceStarted(Result<(), HelperServiceFailure>),
    /// Something the channel reader saw.
    Channel(ChannelEvent),
    Stop,
}

/// What the channel reader saw on the OS connection.
pub enum ChannelEvent {
    MessageArrived(ChannelMessage),
    Disconnected,
}

/// Whether the manager goes on taking work.
#[derive(PartialEq, Eq)]
enum Flow {
    Continue,
    Stop,
}

/// The connection to the Helper, while it is up.
struct Link {
    connection: Arc<Connection>,
    reader: JoinHandle<()>,
    /// The kinds of the requests sent and not answered yet, one for each request.
    waiting: Vec<RequestKind>,
    /// Whether the Helper told it was stopping.
    helper_stopping: bool,
}

/// The app's end of the channels between the app and the Helper.
pub struct HelperLinkManager {
    service: ServiceClient,
    queue: Sender<HelperLinkWork>,
    work: Mutex<Receiver<HelperLinkWork>>,
    link: Mutex<Option<Link>>,
}

impl HelperLinkManager {
    /// Creates the manager with the client it tells the main service through.
    #[must_use]
    pub fn new(service: ServiceClient) -> Self {
        let (queue, work) = mpsc::channel();
        Self {
            service,
            queue,
            work: Mutex::new(work),
            link: Mutex::new(None),
        }
    }

    /// Puts one piece of work into the manager's queue.
    ///
    /// # Panics
    ///
    /// Panics if the other end of the queue is gone, which the manager holds.
    pub fn push(&self, work: HelperLinkWork) {
        self.queue
            .send(work)
            .expect("the manager holds the other end of its queue");
    }

    /// Takes the manager's work one at a time until it is told to stop, then closes the connection
    /// to the Helper.
    pub fn run(&self) {
        while self.take(self.next_work()) == Flow::Continue {}
        self.stop();
    }

    fn next_work(&self) -> HelperLinkWork {
        self.work
            .lock()
            .expect("no thread panicked with it")
            .recv()
            .expect("the manager holds the other end of its queue")
    }

    fn take(&self, work: HelperLinkWork) -> Flow {
        match work {
            HelperLinkWork::StartAndConnect => return self.start_and_connect(),
            HelperLinkWork::Send(request) => self.send(&request),
            HelperLinkWork::Channel(event) => self.handle(&event),
            HelperLinkWork::ServiceStarted(_) => {
                panic!("the Helper's service is waited for only while the Helper is started")
            }
            HelperLinkWork::Stop => return Flow::Stop,
        }
        Flow::Continue
    }

    /// Has the Helper's service run, connects to the Helper and negotiates with it. While it
    /// waits, a request is reported back as unanswered, and a stop ends the waiting.
    fn start_and_connect(&self) -> Flow {
        let queue = self.queue.clone();
        thread::spawn(move || {
            let _ = queue.send(HelperLinkWork::ServiceStarted(Self::run_service()));
        });
        let Some(started) = self.wait_while_starting(|work| match work {
            HelperLinkWork::ServiceStarted(started) => Ok(started),
            work => Err(work),
        }) else {
            return Flow::Stop;
        };
        if let Err(failure) = started {
            self.fail(HelperStartFailure::Service(failure));
            return Flow::Continue;
        }
        let connection = match Connection::connect(HELPER_CONNECTION_NAME, MAX_MESSAGE_BYTES) {
            Ok(connection) => Arc::new(connection),
            Err(error) => {
                self.fail(HelperStartFailure::Connection(error));
                return Flow::Continue;
            }
        };
        let reader = self.read(Arc::clone(&connection));
        let _ = connection.send(&encode(&rules::app_versions()));
        let Some(first) = self.wait_while_starting(|work| match work {
            HelperLinkWork::Channel(event) => Ok(event),
            work => Err(work),
        }) else {
            self.close_while_starting(&connection, reader);
            return Flow::Stop;
        };
        match rules::negotiation(&first) {
            Ok(()) => {
                *self.link.lock().expect("no thread panicked with it") = Some(Link {
                    connection,
                    reader,
                    waiting: Vec::new(),
                    helper_stopping: false,
                });
                self.service.push(ServiceMessage::HelperConnected);
                Flow::Continue
            }
            Err(failure) => {
                let flow = match failure {
                    NegotiationFailure::Closed => {
                        reader.join().expect("the channel reader does not panic");
                        Flow::Continue
                    }
                    NegotiationFailure::Unreadable | NegotiationFailure::Version(_) => {
                        self.close_while_starting(&connection, reader)
                    }
                };
                self.fail(HelperStartFailure::Negotiation(failure));
                flow
            }
        }
    }

    /// Waits for the work `wanted` takes while the Helper is started; `wanted` gives back the work
    /// it does not take. A request is reported back as unanswered meanwhile. None when the manager
    /// is told to stop.
    fn wait_while_starting<T>(
        &self,
        wanted: impl Fn(HelperLinkWork) -> Result<T, HelperLinkWork>,
    ) -> Option<T> {
        loop {
            match wanted(self.next_work()) {
                Ok(taken) => return Some(taken),
                Err(HelperLinkWork::Send(request)) => self
                    .service
                    .push(ServiceMessage::HelperUnanswered(request.kind())),
                Err(HelperLinkWork::Stop) => return None,
                Err(
                    HelperLinkWork::StartAndConnect
                    | HelperLinkWork::ServiceStarted(_)
                    | HelperLinkWork::Channel(_),
                ) => {
                    panic!("no other start nor channel event comes while the Helper is started")
                }
            }
        }
    }

    /// Closes a connection whose negotiation did not succeed, and waits until its reader saw the
    /// end. What arrives on it meanwhile is dropped, and a request is reported back as unanswered.
    fn close_while_starting(&self, connection: &Connection, reader: JoinHandle<()>) -> Flow {
        connection.close();
        let mut flow = Flow::Continue;
        loop {
            match self.next_work() {
                HelperLinkWork::Channel(ChannelEvent::Disconnected) => break,
                HelperLinkWork::Channel(ChannelEvent::MessageArrived(_)) => {}
                HelperLinkWork::Send(request) => self
                    .service
                    .push(ServiceMessage::HelperUnanswered(request.kind())),
                HelperLinkWork::Stop => flow = Flow::Stop,
                HelperLinkWork::StartAndConnect | HelperLinkWork::ServiceStarted(_) => {
                    panic!("no other start comes while a connection is closed")
                }
            }
        }
        reader.join().expect("the channel reader does not panic");
        flow
    }

    /// Starts the thread that hands on what arrives on `connection`, then its end.
    fn read(&self, connection: Arc<Connection>) -> JoinHandle<()> {
        let queue = self.queue.clone();
        thread::spawn(move || {
            loop {
                match connection.receive() {
                    Ok(Some(message)) => {
                        let event = ChannelEvent::MessageArrived(ChannelMessage(message));
                        let _ = queue.send(HelperLinkWork::Channel(event));
                    }
                    Ok(None) => break,
                    Err(error) => {
                        LogManager::record_app(
                            None,
                            LogLevel::Error,
                            &format!("the connection to the Helper cannot be read: {error}"),
                        );
                        break;
                    }
                }
            }
            let _ = queue.send(HelperLinkWork::Channel(ChannelEvent::Disconnected));
        })
    }

    /// Sends the request on the request channel, where it waits for its answer. A request made
    /// while the Helper is not connected is reported back as unanswered.
    fn send(&self, request: &AppRequest) {
        let mut held = self.link.lock().expect("no thread panicked with it");
        if let Some(link) = held.as_mut()
            && link.connection.send(&AppMessage::encode(request)).is_ok()
        {
            link.waiting.push(request.kind());
            return;
        }
        drop(held);
        self.service
            .push(ServiceMessage::HelperUnanswered(request.kind()));
    }

    fn handle(&self, event: &ChannelEvent) {
        match event {
            ChannelEvent::MessageArrived(message) => self.take_message(message),
            ChannelEvent::Disconnected => self.disconnected(),
        }
    }

    /// Hands on a message by its channel. A log line is recorded and does not go to the main
    /// service; a message that cannot be read is recorded as an error and dropped.
    fn take_message(&self, message: &ChannelMessage) {
        match HelperMessage::decode(&message.0) {
            Ok(HelperMessage::Response(response)) => {
                self.answered(response.kind());
                self.service.push(ServiceMessage::HelperReplied(response));
            }
            Ok(HelperMessage::StateChange(StateChange::Vpn(change))) => {
                self.service
                    .push(ServiceMessage::HelperVpnStateChanged(change));
            }
            Ok(HelperMessage::StateChange(StateChange::ExceptionRoute(change))) => {
                self.service
                    .push(ServiceMessage::HelperExceptionRouteStateChanged(change));
            }
            Ok(HelperMessage::StateChange(StateChange::HelperStopping(_))) => {
                self.link
                    .lock()
                    .expect("no thread panicked with it")
                    .as_mut()
                    .expect("a message arrives on a connection that is up")
                    .helper_stopping = true;
            }
            Ok(HelperMessage::Log(line)) => LogManager::record_helper(line),
            Err(_) => LogManager::record_app(
                None,
                LogLevel::Error,
                "a message from the Helper cannot be read",
            ),
        }
    }

    /// Takes one request of the answer's kind off the requests waiting for an answer.
    fn answered(&self, kind: RequestKind) {
        let mut held = self.link.lock().expect("no thread panicked with it");
        let waiting = &mut held
            .as_mut()
            .expect("an answer arrives on a connection that is up")
            .waiting;
        let index = waiting
            .iter()
            .position(|sent| *sent == kind)
            .expect("a request of the answer's kind waits for it");
        waiting.remove(index);
    }

    /// Reports the requests still waiting for an answer as unanswered, then the closing: as the
    /// Helper's stop when the Helper told it was stopping.
    fn disconnected(&self) {
        let link = self
            .link
            .lock()
            .expect("no thread panicked with it")
            .take()
            .expect("the connection that closed was up");
        link.reader
            .join()
            .expect("the channel reader does not panic");
        for kind in link.waiting {
            self.service.push(ServiceMessage::HelperUnanswered(kind));
        }
        match rules::closing(link.helper_stopping) {
            Closing::HelperStopped => self.fail(HelperStartFailure::HelperStopped),
            Closing::Lost => self.service.push(ServiceMessage::HelperDisconnected),
        }
    }

    /// Closes the connection to the Helper and waits until its reader ended.
    fn stop(&self) {
        let Some(link) = self.link.lock().expect("no thread panicked with it").take() else {
            return;
        };
        link.connection.close();
        link.reader
            .join()
            .expect("the channel reader does not panic");
    }

    /// Records why the Helper cannot be used and reports it to the main service.
    fn fail(&self, failure: HelperStartFailure) {
        let (level, text) = log_line(&failure);
        LogManager::record_app(None, level, &text);
        self.service
            .push(ServiceMessage::HelperStartFailed(failure));
    }
}

/// The level and words of the log line for why the Helper cannot be used. The Helper's stop that
/// was asked for is recorded at info level.
fn log_line(failure: &HelperStartFailure) -> (LogLevel, String) {
    let reason = match failure {
        HelperStartFailure::HelperStopped => {
            return (
                LogLevel::Info,
                "the Helper stopped as it was asked to; it is not started again".to_owned(),
            );
        }
        HelperStartFailure::Service(HelperServiceFailure::NotInstalled) => {
            "the Helper service is not installed".to_owned()
        }
        HelperStartFailure::Service(HelperServiceFailure::Disabled) => {
            "the Helper service is turned off".to_owned()
        }
        HelperStartFailure::Service(HelperServiceFailure::NoPermission) => {
            "this user may not start the Helper service".to_owned()
        }
        HelperStartFailure::Service(HelperServiceFailure::StoppedWhileStarting) => {
            "the Helper service stopped while it started".to_owned()
        }
        HelperStartFailure::Service(HelperServiceFailure::Os(code)) => {
            format!("the Helper service cannot be run (error {code})")
        }
        HelperStartFailure::Connection(error) => {
            format!("the connection to the Helper cannot be made: {error}")
        }
        HelperStartFailure::Negotiation(NegotiationFailure::Closed) => {
            "the connection to the Helper ended before the Helper answered the negotiation"
                .to_owned()
        }
        HelperStartFailure::Negotiation(NegotiationFailure::Unreadable) => {
            "the Helper's answer to the negotiation cannot be read".to_owned()
        }
        HelperStartFailure::Negotiation(NegotiationFailure::Version(version)) => {
            format!("the Helper speaks protocol version {version}, which this app does not")
        }
    };
    (
        LogLevel::Error,
        format!("the Helper could not be started: {reason}"),
    )
}
