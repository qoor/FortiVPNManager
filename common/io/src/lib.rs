mod transport;

use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

use fvm_common_base::protocol::frame::{FrameParser, FrameTooLong, frame};

use crate::transport::{Transport, TransportEvent};

/// The Helper's end of a connection point: the place apps connect to.
pub struct Listener {
    listener: <IoLoop as Transport>::Listener,
    max_message_bytes: usize,
}

impl Listener {
    /// Opens the connection point `name`. A message longer than `max_message_bytes` is not taken
    /// from a connection.
    ///
    /// # Errors
    ///
    /// Returns the error when the connection point cannot be opened.
    pub fn open(name: &str, max_message_bytes: usize) -> io::Result<Self> {
        Ok(Self {
            listener: IoLoop::open(name, max_message_bytes + 4)?,
            max_message_bytes,
        })
    }

    /// Waits for the next connection. While what the connection sent is not passed to the app, the
    /// connection takes nothing more from the app.
    ///
    /// # Errors
    ///
    /// Returns the error when the connection point cannot take connections.
    pub fn accept(&self) -> io::Result<Connection> {
        Ok(Connection::start(
            IoLoop::accept(&self.listener)?,
            true,
            self.max_message_bytes,
        ))
    }
}

/// One connection between an app and the Helper, over which whole messages go both ways. Sending
/// does not wait: what is sent waits in the connection until it is written. Closing or dropping
/// the connection closes it once what was sent is written and passed to the other end.
pub struct Connection {
    state: Arc<ConnectionState>,
    waker: <IoLoop as Transport>::Waker,
    flusher: <IoLoop as Transport>::Flusher,
    peer_user: Option<u32>,
    receiving: Mutex<Receiving>,
    max_message_bytes: usize,
}

/// What a connection and its I/O loop share.
struct ConnectionState {
    send_queue: Mutex<SendQueue>,
    /// Notified when everything sent is written, or the connection ended.
    drained: Condvar,
}

struct SendQueue {
    /// The frames to write, oldest first.
    pending: VecDeque<Vec<u8>>,
    write_pending: bool,
    closed: bool,
    ended: bool,
}

/// What `receive` takes from the I/O loop, in the order it arrived.
enum RecvEvent {
    /// Bytes read, in any split.
    Data(Vec<u8>),
    /// The connection ended.
    End,
    /// The connection failed with the error, which ends it.
    Failed(io::Error),
}

/// The receiving half of a connection: what the I/O loop read, and the messages it makes up.
struct Receiving {
    received: mpsc::Receiver<RecvEvent>,
    parser: FrameParser,
    ended: bool,
}

/// What the I/O loop of a connection holds, on a thread of its own.
struct IoLoop {
    transport: <IoLoop as Transport>::Connection,
    state: Arc<ConnectionState>,
    received: Sender<RecvEvent>,
    /// Whether a writing in progress stops the reading: set for a connection a `Listener` took.
    backpressure: bool,
}

impl Connection {
    /// Connects to the connection point `name`. A message longer than `max_message_bytes` is not
    /// taken from the connection.
    ///
    /// # Errors
    ///
    /// Returns the error when the connection cannot be made, as when the connection point is not
    /// there.
    pub fn connect(name: &str, max_message_bytes: usize) -> io::Result<Self> {
        Ok(Self::start(
            IoLoop::connect(name, max_message_bytes + 4)?,
            false,
            max_message_bytes,
        ))
    }

    fn start(
        transport: <IoLoop as Transport>::Connection,
        backpressure: bool,
        max_message_bytes: usize,
    ) -> Self {
        let state = Arc::new(ConnectionState {
            send_queue: Mutex::new(SendQueue {
                pending: VecDeque::new(),
                write_pending: false,
                closed: false,
                ended: false,
            }),
            drained: Condvar::new(),
        });
        let (sender, received) = mpsc::channel();
        let connection = Self {
            state: Arc::clone(&state),
            waker: IoLoop::waker(&transport),
            flusher: IoLoop::flusher(&transport),
            peer_user: IoLoop::peer(&transport).ok(),
            receiving: Mutex::new(Receiving {
                received,
                parser: FrameParser::default(),
                ended: false,
            }),
            max_message_bytes,
        };
        let io_loop = IoLoop {
            transport,
            state,
            received: sender,
            backpressure,
        };
        thread::spawn(move || io_loop.run_loop());
        connection
    }

    /// Puts one message in to be written, without waiting for it to be.
    ///
    /// # Errors
    ///
    /// Returns the error when the connection has ended or was closed.
    ///
    /// # Panics
    ///
    /// Panics if the message is 4 GiB or longer, or a thread panicked with the send queue.
    pub fn send(&self, message: &[u8]) -> io::Result<()> {
        let mut send_queue = self.state.send_queue();
        if send_queue.ended || send_queue.closed {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        send_queue.pending.push_back(frame(message));
        drop(send_queue);
        IoLoop::wake(&self.waker);
        Ok(())
    }

    /// Waits until everything sent is written and passed to the other end, or the connection
    /// ended.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked with the send queue.
    pub fn flush(&self) {
        let mut send_queue = self.state.send_queue();
        while !send_queue.ended && (send_queue.write_pending || !send_queue.pending.is_empty()) {
            send_queue = self
                .state
                .drained
                .wait(send_queue)
                .expect("no thread panicked with the send queue");
        }
        let ended = send_queue.ended;
        drop(send_queue);
        if !ended {
            IoLoop::flush(&self.flusher);
        }
    }

    /// The user the program at the other end runs as: the number of the user on macOS, of its
    /// sign-in session on Windows.
    ///
    /// # Errors
    ///
    /// Returns the error when the system did not say.
    pub fn peer_user(&self) -> io::Result<u32> {
        self.peer_user.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "the system did not say who the other end runs as",
            )
        })
    }

    /// Takes the next message, waiting for its bytes to arrive. `None` is the end of the
    /// connection, and stays the answer from then on; a connection that ends inside a message has
    /// ended.
    ///
    /// # Errors
    ///
    /// Returns the error when the next message is longer than the connection takes, or the
    /// connection failed other than by ending. The connection is of no use after that.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked while it received here.
    pub fn receive(&self) -> io::Result<Option<Vec<u8>>> {
        let mut receiving = self
            .receiving
            .lock()
            .expect("no thread panicked in receive");
        loop {
            match receiving.parser.next_message(self.max_message_bytes) {
                Ok(Some(message)) => return Ok(Some(message)),
                Ok(None) => {}
                Err(FrameTooLong) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "what arrived is not a message the connection takes",
                    ));
                }
            }
            if receiving.ended {
                return Ok(None);
            }
            match receiving.received.recv() {
                Ok(RecvEvent::Data(bytes)) => receiving.parser.push(&bytes),
                Ok(RecvEvent::End) | Err(_) => receiving.ended = true,
                Ok(RecvEvent::Failed(error)) => {
                    receiving.ended = true;
                    return Err(error);
                }
            }
        }
    }

    /// Closes the connection once what was sent is written and passed to the other end. The other
    /// end's `receive` then ends, and so does the one here.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked with the send queue.
    pub fn close(&self) {
        self.state.send_queue().closed = true;
        IoLoop::wake(&self.waker);
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.close();
    }
}

impl ConnectionState {
    fn send_queue(&self) -> MutexGuard<'_, SendQueue> {
        self.send_queue
            .lock()
            .expect("no thread panicked with the send queue")
    }
}

impl IoLoop {
    /// Reads and writes until the connection ends or fails, or until it is closed and everything
    /// sent is written; then lets those waiting know.
    fn run_loop(mut self) {
        let result = self.event_loop();
        let mut send_queue = self.state.send_queue();
        send_queue.ended = true;
        send_queue.pending.clear();
        self.state.drained.notify_all();
        drop(send_queue);
        let last = match result {
            Ok(()) => {
                Self::flush(&Self::flusher(&self.transport));
                RecvEvent::End
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::BrokenPipe | io::ErrorKind::UnexpectedEof
                ) =>
            {
                RecvEvent::End
            }
            Err(error) => RecvEvent::Failed(error),
        };
        let _ = self.received.send(last);
        Self::close(self.transport);
    }

    /// Ok when the connection was closed with everything sent written; the end or the error of
    /// the transport otherwise.
    fn event_loop(&mut self) -> io::Result<()> {
        let mut write_pending = false;
        let mut read_pending = false;
        loop {
            if !write_pending {
                let mut send_queue = self.state.send_queue();
                match send_queue.pending.pop_front() {
                    Some(bytes) => {
                        send_queue.write_pending = true;
                        drop(send_queue);
                        Self::start_write(&mut self.transport, &bytes)?;
                        write_pending = true;
                    }
                    None if send_queue.closed => return Ok(()),
                    None => {}
                }
            }
            let held_back = self.backpressure && write_pending;
            if !read_pending && !held_back {
                Self::start_read(&mut self.transport)?;
                read_pending = true;
            }
            match Self::wait(&mut self.transport) {
                TransportEvent::Wakeup => {}
                TransportEvent::WriteDone(done) => {
                    write_pending = false;
                    done?;
                    let mut send_queue = self.state.send_queue();
                    send_queue.write_pending = false;
                    if send_queue.pending.is_empty() {
                        self.state.drained.notify_all();
                    }
                }
                TransportEvent::ReadDone(read) => {
                    read_pending = false;
                    let _ = self.received.send(RecvEvent::Data(read?));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
