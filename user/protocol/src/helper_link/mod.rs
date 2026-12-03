use fvm_common_base::protocol::{AppRequest, ChannelMessage};

use crate::service::ServiceClient;

/// One piece of work for the Helper link manager.
pub enum HelperLinkWork {
    /// Start the Helper service when it is not running, and connect to it.
    StartAndConnect,
    /// Send a request to the Helper.
    Send(AppRequest),
    /// Something the channel reader saw.
    Channel(ChannelEvent),
    Stop,
}

/// What the channel reader saw on the OS connection.
pub enum ChannelEvent {
    MessageArrived(ChannelMessage),
    Disconnected,
}

/// The app's end of the channels between the app and the Helper.
pub struct HelperLinkManager;

impl HelperLinkManager {
    /// Creates the manager with the client it tells the main service through.
    #[must_use]
    pub fn new(_service: ServiceClient) -> Self {
        todo!("create the manager");
        // 1. Create the queue that holds the manager's work.
        // 2. Keep the client for reporting to the main service.
    }

    /// Puts one piece of work into the manager's queue.
    pub fn push(&self, _work: HelperLinkWork) {
        todo!("put the work into the work queue");
    }

    /// Takes the manager's work one at a time until it is told to stop.
    pub fn run(&self) {
        loop {
            match self.next_work() {
                HelperLinkWork::StartAndConnect => self.start_and_connect(),
                HelperLinkWork::Send(request) => self.send(&request),
                HelperLinkWork::Channel(event) => self.handle(&event),
                HelperLinkWork::Stop => break,
            }
        }
        self.stop();
    }

    fn next_work(&self) -> HelperLinkWork {
        todo!("wait for the next work");
    }

    fn start_and_connect(&self) {
        todo!("start the Helper service when it is not running, and connect to it");
        // 1. Ask the OS whether the Helper service runs, and start it when it does not.
        // 2. Open the connection to the Helper and start the thread that reads what it sends.
        // 3. Negotiate with the Helper: send the range of protocol versions the app can speak. The
        //    connection is up when the Helper's answer can be read and its version is in that
        //    range, and that it is up is reported to the main service; otherwise the connection
        //    is closed and the step has failed.
        //
        // A step that fails is reported with its name and the reason.
    }

    fn send(&self, _request: &AppRequest) {
        todo!("send the request to the Helper");
        // The request goes out on the request channel, and the count of the requests of its kind
        // waiting for an answer goes up by one.
        // A request made while the Helper is not connected is reported back as unanswered.
    }

    fn handle(&self, _event: &ChannelEvent) {
        todo!("handle what the channel reader saw");
        // A message arrived, sorted by its channel:
        // - An answer is reported by its kind, and the count of its kind goes down by one.
        // - A state change is reported to the main service, as a change of the VPN connection
        //   state or of the exception routes' state.
        // - A log line is recorded through the log manager; it does not go to the main service.
        // - A message that cannot be read is recorded in the log as an error and dropped.
        //
        // The connection closed:
        // - As many requests of each kind as are still waiting for an answer are reported back as
        //   unanswered, and the closing is reported to the main service.
    }

    fn stop(&self) {
        todo!("close the connection to the Helper and end the reader thread");
    }
}
