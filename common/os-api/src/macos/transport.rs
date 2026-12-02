use std::collections::VecDeque;
use std::ffi::CString;
use std::io;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use super::xpc::{XpcConnection, XpcEvent};

/// How many connections a connection point holds that `accept` has not given out, with no more
/// taken from the system until one is.
const HELD_CONNECTIONS: usize = 8;

/// How many sent messages may not have left the connection's send queue while a writing is done.
const SEND_WINDOW: usize = 8;

fn name_of(name: &str) -> CString {
    CString::new(name).expect("the name holds no NUL")
}

/// The Helper's end of a connection point: the place apps connect to.
pub struct Listener {
    point: XpcConnection,
    accepted: Mutex<Receiver<Option<Transport>>>,
    #[cfg(any(test, feature = "test-support"))]
    max_frame_bytes: usize,
}

impl Listener {
    /// Opens the connection point `name`, a Mach service the system registered for this program.
    /// A message whose data is longer than `max_frame_bytes` is not taken from a connection.
    ///
    /// # Errors
    ///
    /// Returns none. A name the system did not register for this program shows as an error of
    /// [`accept`](Self::accept).
    ///
    /// # Panics
    ///
    /// Panics if `name` holds a NUL.
    pub fn open(name: &str, max_frame_bytes: usize) -> io::Result<Self> {
        Ok(Self::start(
            XpcConnection::service_point(&name_of(name)),
            max_frame_bytes,
        ))
    }

    fn start(point: XpcConnection, max_frame_bytes: usize) -> Self {
        let (sender, accepted) = mpsc::sync_channel(HELD_CONNECTIONS - 1);
        point.set_event_handler(move |event| {
            let taken = match event {
                XpcEvent::Connection(connection) => {
                    Some(Transport::start(connection, max_frame_bytes))
                }
                XpcEvent::Message(_) | XpcEvent::Ended => None,
            };
            let _ = sender.send(taken);
        });
        point.resume();
        Self {
            point,
            accepted: Mutex::new(accepted),
            #[cfg(any(test, feature = "test-support"))]
            max_frame_bytes,
        }
    }

    /// Waits for the next connection. A connection shows once its first message is on its way.
    ///
    /// # Errors
    ///
    /// Returns the error when the connection point cannot take connections, as when the system
    /// did not register its name for this program.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked while it waited here.
    pub fn accept(&self) -> io::Result<Transport> {
        let accepted = self.accepted.lock().expect("no thread panicked in accept");
        match accepted.recv() {
            Ok(Some(transport)) => Ok(transport),
            Ok(None) | Err(_) => Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "the connection point takes no connections",
            )),
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Listener {
    /// A connection point that this program can take connections at, and connect to, without a
    /// name the system registered.
    ///
    /// # Errors
    ///
    /// Returns none.
    pub fn for_tests(max_frame_bytes: usize) -> io::Result<Self> {
        Ok(Self::start(
            XpcConnection::anonymous_point(),
            max_frame_bytes,
        ))
    }

    /// A transport connected to this connection point.
    ///
    /// # Errors
    ///
    /// Returns none.
    pub fn connect_for_tests(&self) -> io::Result<Transport> {
        Ok(Transport::start(
            XpcConnection::to_point(&self.point),
            self.max_frame_bytes,
        ))
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.point.cancel();
    }
}

/// One connection between an app and the Helper, carrying bytes both ways. A writing and a reading
/// can be in progress at once; `wait` reports when one of them finishes, or when the transport is
/// woken. Dropping it closes the connection once what was sent has left its send queue.
pub struct Transport {
    xpc: XpcConnection,
    shared: Arc<Shared>,
    reading: bool,
    writing: bool,
}

/// What a transport shares with the handler of its connection and with its wakers.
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

/// What finished, as `wait` reports it.
pub enum TransportEvent {
    /// The transport was woken.
    Wakeup,
    WriteDone(io::Result<()>),
    /// What arrived: bytes in any split.
    ReadDone(io::Result<Vec<u8>>),
}

impl Transport {
    /// Connects to the connection point `name`, a Mach service of the system. A message whose data
    /// is longer than `max_frame_bytes` is not taken from the connection.
    ///
    /// The connection is made when the first message is sent. A connection point that is not there
    /// shows as the end of the connection.
    ///
    /// # Errors
    ///
    /// Returns none.
    ///
    /// # Panics
    ///
    /// Panics if `name` holds a NUL.
    pub fn connect(name: &str, max_frame_bytes: usize) -> io::Result<Self> {
        Ok(Self::start(
            XpcConnection::to_service(&name_of(name)),
            max_frame_bytes,
        ))
    }

    fn start(xpc: XpcConnection, max_frame_bytes: usize) -> Self {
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
        xpc.set_event_handler(move |event| {
            let mut state = handled.state();
            match event {
                XpcEvent::Message(data) => {
                    let arrival = match data {
                        Some(data) if data.len() <= max_frame_bytes => Arrival::Data(data.to_vec()),
                        Some(_) | None => Arrival::Unreadable,
                    };
                    state.arrived.push_back(arrival);
                }
                XpcEvent::Connection(_) | XpcEvent::Ended => state.ended = true,
            }
            handled.changed.notify_all();
        });
        xpc.resume();
        Self {
            xpc,
            shared,
            reading: false,
            writing: false,
        }
    }

    /// Starts writing `bytes`. One writing is in progress at a time.
    ///
    /// # Errors
    ///
    /// Returns none.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked with the transport's state.
    pub fn start_write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.xpc.send(bytes);
        let mut state = self.shared.state();
        state.sent += 1;
        if !state.barrier_pending {
            state.barrier_pending = true;
            let upto = state.sent;
            drop(state);
            schedule_barrier(&self.xpc, &self.shared, upto);
        }
        self.writing = true;
        Ok(())
    }

    /// Starts reading what arrives next. One reading is in progress at a time.
    ///
    /// # Errors
    ///
    /// Returns none.
    pub fn start_read(&mut self) -> io::Result<()> {
        self.reading = true;
        Ok(())
    }

    /// Waits until the writing or the reading in progress finishes, or the transport is woken; a
    /// finished writing or reading is reported before a wakeup. A writing finishes once no more
    /// sent messages are in the send queue than may be.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked with the transport's state.
    pub fn wait(&mut self) -> TransportEvent {
        let mut state = self.shared.state();
        loop {
            if self.writing && (state.ended || state.sent - state.dispatched <= SEND_WINDOW as u64)
            {
                self.writing = false;
                return TransportEvent::WriteDone(if state.ended {
                    Err(io::ErrorKind::BrokenPipe.into())
                } else {
                    Ok(())
                });
            }
            if self.reading {
                if let Some(arrival) = state.arrived.pop_front() {
                    self.reading = false;
                    return TransportEvent::ReadDone(match arrival {
                        Arrival::Data(data) => Ok(data),
                        Arrival::Unreadable => Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "what arrived is not a message the connection takes",
                        )),
                    });
                }
                if state.ended {
                    self.reading = false;
                    return TransportEvent::ReadDone(Err(io::ErrorKind::BrokenPipe.into()));
                }
            }
            if state.woken {
                state.woken = false;
                return TransportEvent::Wakeup;
            }
            state = self.shared.wait(state);
        }
    }

    /// What other threads wake `wait` with.
    #[must_use]
    pub fn waker(&self) -> Waker {
        Waker(Arc::clone(&self.shared))
    }

    /// What other threads wait with until what was written has left the send queue.
    #[must_use]
    pub fn flusher(&self) -> Flusher {
        Flusher(self.xpc.clone())
    }

    /// The user the program at the other end runs as: the number of the user.
    ///
    /// # Errors
    ///
    /// Returns none.
    pub fn peer_user(&self) -> io::Result<u32> {
        Ok(self.xpc.peer_user())
    }
}

impl Drop for Transport {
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

/// Wakes the `wait` of a transport from another thread.
#[derive(Clone)]
pub struct Waker(Arc<Shared>);

impl Waker {
    /// Has the transport's `wait` return, now or when it is called next.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked with the transport's state.
    pub fn wake(&self) {
        self.0.state().woken = true;
        self.0.changed.notify_all();
    }
}

/// Waits, from another thread, until what a transport wrote has left its send queue.
pub struct Flusher(XpcConnection);

impl Flusher {
    /// Waits until what was written before has left the send queue.
    pub fn flush(&self) {
        let (taken, wait) = mpsc::channel();
        self.0.send_barrier(move || {
            let _ = taken.send(());
        });
        let _ = wait.recv();
    }
}

#[cfg(test)]
mod tests;
