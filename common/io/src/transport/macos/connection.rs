use std::collections::VecDeque;
use std::ffi::{CStr, CString};
use std::io;
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use fvm_common_os_api::xpc::{InactiveXpcConnection, XpcConnection, XpcDictionary, XpcEvent};

use crate::transport::TransportEvent;

/// How many sent messages may not have left the connection's send queue while a writing is done.
const SEND_WINDOW: usize = 8;

/// The key a message's data goes under in the dictionary sent.
const MESSAGE: &CStr = c"message";

pub(super) fn name_of(name: &str) -> CString {
    CString::new(name).expect("the name holds no NUL")
}

/// One connection between an app and the Helper. Dropping it closes the connection once what was
/// sent has left its send queue.
pub struct Connection {
    xpc: XpcConnection,
    shared: Arc<Shared>,
    reading: bool,
    writing: bool,
}

/// What a connection shares with the handler of its XPC connection and with its wakers.
struct Shared {
    state: Mutex<State>,
    /// Notified when the state changes.
    changed: Condvar,
}

struct State {
    /// The messages that arrived, oldest first.
    arrived: VecDeque<Arrival>,
    ended: bool,
    woken: bool,
    /// How many messages were sent.
    sent: u64,
    /// How many of them have left the send queue, as the last barrier that ran showed.
    dispatched: u64,
    /// Whether a barrier is scheduled and has not run yet.
    barrier_pending: bool,
}

/// A message that arrived: its data, or none that the connection takes.
enum Arrival {
    Data(Vec<u8>),
    Unreadable,
}

/// Connects to the connection point `name`, a Mach service of the system. A message whose data is
/// longer than `max_frame_bytes` is not taken from the connection.
///
/// The connection is made when the first message is sent. A connection point that is not there
/// shows as the end of the connection.
///
/// # Panics
///
/// Panics if `name` holds a NUL.
pub(super) fn connect(name: &str, max_frame_bytes: usize) -> Connection {
    start(
        XpcConnection::create_mach_service(&name_of(name), true),
        max_frame_bytes,
    )
}

/// Starts `xpc`, a connection this program created or one a connection point received.
pub(super) fn start(xpc: InactiveXpcConnection, max_frame_bytes: usize) -> Connection {
    let shared = Arc::new(Shared {
        state: Mutex::new(State {
            arrived: VecDeque::new(),
            ended: false,
            woken: false,
            sent: 0,
            dispatched: 0,
            barrier_pending: false,
        }),
        changed: Condvar::new(),
    });
    let handled = Arc::clone(&shared);
    let xpc = xpc.activate(move |event| {
        let mut state = handled.state();
        match event {
            XpcEvent::Message(message) => {
                let arrival = match message.get_data(MESSAGE) {
                    Some(data) if data.len() <= max_frame_bytes => Arrival::Data(data.to_vec()),
                    Some(_) | None => Arrival::Unreadable,
                };
                state.arrived.push_back(arrival);
            }
            XpcEvent::Connection(_) | XpcEvent::Error => state.ended = true,
        }
        handled.changed.notify_all();
    });
    Connection {
        xpc,
        shared,
        reading: false,
        writing: false,
    }
}

/// Starts writing `bytes`.
///
/// # Panics
///
/// Panics if a thread panicked with the connection's state.
pub(super) fn start_write(connection: &mut Connection, bytes: &[u8]) {
    let mut message = XpcDictionary::create();
    message.set_data(MESSAGE, bytes);
    connection.xpc.send_message(&message);
    drop(message);
    let mut state = connection.shared.state();
    state.sent += 1;
    if !state.barrier_pending {
        state.barrier_pending = true;
        let upto = state.sent;
        drop(state);
        schedule_barrier(&connection.xpc, &connection.shared, upto);
    }
    connection.writing = true;
}

/// Starts reading what arrives next.
pub(super) fn start_read(connection: &mut Connection) {
    connection.reading = true;
}

/// Waits until the writing or the reading in progress finishes, or the connection is woken. A
/// writing finishes once no more sent messages are in the send queue than may be.
///
/// # Panics
///
/// Panics if a thread panicked with the connection's state.
pub(super) fn wait(connection: &mut Connection) -> TransportEvent {
    let mut state = connection.shared.state();
    loop {
        if connection.writing
            && (state.ended || state.sent - state.dispatched <= SEND_WINDOW as u64)
        {
            connection.writing = false;
            return TransportEvent::WriteDone(if state.ended {
                Err(io::ErrorKind::BrokenPipe.into())
            } else {
                Ok(())
            });
        }
        if connection.reading {
            if let Some(arrival) = state.arrived.pop_front() {
                connection.reading = false;
                return TransportEvent::ReadDone(match arrival {
                    Arrival::Data(data) => Ok(data),
                    Arrival::Unreadable => Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "what arrived is not a message the connection takes",
                    )),
                });
            }
            if state.ended {
                connection.reading = false;
                return TransportEvent::ReadDone(Err(io::ErrorKind::BrokenPipe.into()));
            }
        }
        if state.woken {
            state.woken = false;
            return TransportEvent::Wakeup;
        }
        state = connection.shared.wait(state);
    }
}

pub(super) fn waker(connection: &Connection) -> Waker {
    Waker(Arc::clone(&connection.shared))
}

/// Has the connection's `wait` return, now or when it is called next.
///
/// # Panics
///
/// Panics if a thread panicked with the connection's state.
pub(super) fn wake(waker: &Waker) {
    waker.0.state().woken = true;
    waker.0.changed.notify_all();
}

pub(super) fn flusher(connection: &Connection) -> Flusher {
    Flusher(connection.xpc.clone())
}

/// Waits until what was written before has left the send queue.
pub(super) fn flush(flusher: &Flusher) {
    let (taken, wait) = mpsc::channel();
    flusher.0.send_barrier(move || {
        let _ = taken.send(());
    });
    let _ = wait.recv();
}

pub(super) fn close(connection: Connection) {
    drop(connection);
}

/// The user the program at the other end runs as: the number of the user.
pub(super) fn peer(connection: &Connection) -> u32 {
    connection.xpc.euid()
}

impl Drop for Connection {
    fn drop(&mut self) {
        let held = self.xpc.clone();
        self.xpc.send_barrier(move || held.cancel());
    }
}

/// Records, once every message sent up to `upto` has left the send queue, that it has, and
/// schedules the next barrier when more was sent meanwhile.
fn schedule_barrier(xpc: &XpcConnection, shared: &Arc<Shared>, upto: u64) {
    let held = xpc.clone();
    let shared = Arc::clone(shared);
    xpc.send_barrier(move || {
        let mut state = shared.state();
        state.dispatched = upto;
        if state.sent > upto {
            let next = state.sent;
            drop(state);
            schedule_barrier(&held, &shared, next);
        } else {
            state.barrier_pending = false;
        }
        shared.changed.notify_all();
    });
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .expect("no thread panicked with the state")
    }

    fn wait<'guard>(&self, state: MutexGuard<'guard, State>) -> MutexGuard<'guard, State> {
        self.changed
            .wait(state)
            .expect("no thread panicked with the state")
    }
}

/// Wakes the `wait` of a connection from another thread.
#[derive(Clone)]
pub struct Waker(Arc<Shared>);

/// Waits, from another thread, until what a connection wrote has left its send queue.
pub struct Flusher(XpcConnection);

#[cfg(test)]
mod tests;
