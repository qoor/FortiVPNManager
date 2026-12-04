use std::io;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};

use fvm_common_os_api::xpc::{InactiveXpcListenerConnection, XpcEvent, XpcListenerConnection};
#[cfg(test)]
use fvm_common_os_api::xpc::{XpcConnection, XpcEndpoint};

use super::connection::{self, Connection, name_of};

/// How many connections a connection point holds that `accept` has not given out, with no more
/// taken from the system until one is.
const HELD_CONNECTIONS: usize = 8;

/// The Helper's end of a connection point: the place apps connect to.
pub struct Listener {
    pub(super) point: XpcListenerConnection,
    accepted: Mutex<Receiver<Option<Connection>>>,
    #[cfg(test)]
    max_frame_bytes: usize,
}

/// Opens the connection point `name`, a Mach service the system registered for this program. A
/// message whose data is longer than `max_frame_bytes` is not taken from a connection. A name the
/// system did not register for this program shows as an error of [`accept`].
///
/// # Panics
///
/// Panics if `name` holds a NUL.
pub(super) fn open(name: &str, max_frame_bytes: usize) -> Listener {
    start(
        XpcListenerConnection::create_mach_service(&name_of(name)),
        max_frame_bytes,
    )
}

fn start(point: InactiveXpcListenerConnection, max_frame_bytes: usize) -> Listener {
    let (sender, accepted) = mpsc::sync_channel(HELD_CONNECTIONS - 1);
    let point = point.activate(move |event| {
        let taken = match event {
            XpcEvent::Connection(arrived) => Some(connection::start(arrived, max_frame_bytes)),
            XpcEvent::Message(_) | XpcEvent::Error => None,
        };
        let _ = sender.send(taken);
    });
    Listener {
        point,
        accepted: Mutex::new(accepted),
        #[cfg(test)]
        max_frame_bytes,
    }
}

/// Waits for the next connection. A connection shows once its first message is on its way.
///
/// # Errors
///
/// Returns the error when the connection point cannot take connections, as when the system did
/// not register its name for this program.
///
/// # Panics
///
/// Panics if a thread panicked while it waited here.
pub(super) fn accept(listener: &Listener) -> io::Result<Connection> {
    let accepted = listener
        .accepted
        .lock()
        .expect("no thread panicked in accept");
    match accepted.recv() {
        Ok(Some(connection)) => Ok(connection),
        Ok(None) | Err(_) => Err(io::Error::new(
            io::ErrorKind::ConnectionAborted,
            "the connection point takes no connections",
        )),
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.point.cancel();
    }
}

/// A connection point that this program can take connections at, and connect to, without a name
/// the system registered.
#[cfg(test)]
pub(super) fn open_for_tests(max_frame_bytes: usize) -> Listener {
    start(XpcListenerConnection::create(), max_frame_bytes)
}

/// A connection to `listener`.
#[cfg(test)]
pub(super) fn connect_for_tests(listener: &Listener) -> Connection {
    let created = XpcConnection::create_from_endpoint(&XpcEndpoint::create(&listener.point));
    connection::start(created, listener.max_frame_bytes)
}
