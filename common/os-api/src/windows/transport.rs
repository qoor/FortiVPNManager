mod io_context;

use std::io;
use std::os::windows::io::{AsHandle, OwnedHandle};
use std::sync::Arc;

use interprocess::os::windows::named_pipe::{
    DuplexPipeStream, PipeListener, PipeListenerOptions, PipeMode, pipe_mode,
};
use interprocess::os::windows::security_descriptor::SecurityDescriptor;
use widestring::{U16CStr, u16cstr};

use self::io_context::{Event, IoContext, flush, wait_any};

/// Who may do what with a connection point, in SDDL: the system account anything, and every account
/// signed in to this PC reading and writing, without opening a connection point of the same name.
const ACCESS: &U16CStr = u16cstr!("D:P(A;;GA;;;SY)(A;;0x12019b;;;AU)");

fn path_of(name: &str) -> String {
    assert!(!name.contains('\0'), "the name holds no NUL");
    format!(r"\\.\pipe\{name}")
}

/// The Helper's end of a connection point: the place apps connect to.
pub struct Listener {
    pipe: PipeListener<pipe_mode::Bytes, pipe_mode::Bytes>,
    max_frame_bytes: usize,
    #[cfg(any(test, feature = "test-support"))]
    name: String,
}

impl Listener {
    /// Opens the connection point `name`, a named pipe that holds `max_frame_bytes` each way.
    ///
    /// # Errors
    ///
    /// Returns the error when the pipe cannot be created, as when one of that name is there
    /// already.
    ///
    /// # Panics
    ///
    /// Panics if `name` holds a NUL.
    pub fn open(name: &str, max_frame_bytes: usize) -> io::Result<Self> {
        Self::open_for(name, ACCESS, max_frame_bytes)
    }

    fn open_for(name: &str, access: &U16CStr, max_frame_bytes: usize) -> io::Result<Self> {
        let buffer = u32::try_from(max_frame_bytes).expect("the pipe's buffer fits in 4 GiB");
        let pipe = PipeListenerOptions::new()
            .path(path_of(name).as_str())
            .mode(PipeMode::Bytes)
            .input_buffer_size_hint(buffer)
            .output_buffer_size_hint(buffer)
            .security_descriptor(Some(SecurityDescriptor::deserialize(access)?))
            .create_duplex::<pipe_mode::Bytes>()?;
        Ok(Self {
            pipe,
            max_frame_bytes,
            #[cfg(any(test, feature = "test-support"))]
            name: name.to_owned(),
        })
    }

    /// Waits for the next connection.
    ///
    /// # Errors
    ///
    /// Returns the error when the pipe cannot take the connection.
    pub fn accept(&self) -> io::Result<Transport> {
        Transport::start(self.pipe.accept()?, self.max_frame_bytes)
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Listener {
    /// A connection point of a name of its own that the account this runs as can take connections
    /// at, and connect to.
    ///
    /// # Errors
    ///
    /// Returns the error when the pipe cannot be created.
    pub fn for_tests(max_frame_bytes: usize) -> io::Result<Self> {
        use std::sync::atomic::{AtomicU32, Ordering};
        /// As `ACCESS`, and the account the tests run as may also take more than one connection.
        const TEST_ACCESS: &U16CStr = u16cstr!("D:P(A;;GA;;;SY)(A;;GA;;;OW)(A;;0x12019b;;;AU)");
        static OPENED: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "fvm-os-api-test-{}-{}",
            std::process::id(),
            OPENED.fetch_add(1, Ordering::Relaxed)
        );
        Self::open_for(&name, TEST_ACCESS, max_frame_bytes)
    }

    /// A transport connected to this connection point.
    ///
    /// # Errors
    ///
    /// Returns the error when the pipe cannot be opened.
    pub fn connect_for_tests(&self) -> io::Result<Transport> {
        Transport::connect(&self.name, self.max_frame_bytes)
    }
}

/// One connection between an app and the Helper, carrying bytes both ways. A writing and a reading
/// can be in progress at once; `wait` reports when one of them finishes, or when the transport is
/// woken.
pub struct Transport {
    writing: Option<IoContext>,
    reading: Option<IoContext>,
    /// The buffer the next reading takes, while no reading is in progress.
    spare: Vec<u8>,
    wakeup: Arc<Event>,
    /// A copy of the pipe's handle that flushers use.
    flushed: Arc<OwnedHandle>,
    /// The sign-in session of the program at the other end, when the system said.
    peer_user: Option<u32>,
    stream: DuplexPipeStream<pipe_mode::Bytes>,
}

/// What finished, as `wait` reports it.
pub enum TransportEvent {
    /// The transport was woken.
    Wakeup,
    WriteDone(io::Result<()>),
    /// What arrived: bytes in any split.
    ReadDone(io::Result<Vec<u8>>),
}

/// What woke `wait`.
#[derive(Clone, Copy)]
enum Woken {
    Wakeup,
    WriteDone,
    ReadDone,
}

impl Transport {
    /// Connects to the connection point `name`, a named pipe. One reading takes `max_frame_bytes` at
    /// most.
    ///
    /// # Errors
    ///
    /// Returns the error when the pipe cannot be opened, as when it is not there.
    ///
    /// # Panics
    ///
    /// Panics if `name` holds a NUL.
    pub fn connect(name: &str, max_frame_bytes: usize) -> io::Result<Self> {
        Self::start(
            DuplexPipeStream::connect_by_path(path_of(name).as_str())?,
            max_frame_bytes,
        )
    }

    fn start(
        stream: DuplexPipeStream<pipe_mode::Bytes>,
        max_frame_bytes: usize,
    ) -> io::Result<Self> {
        Ok(Self {
            writing: None,
            reading: None,
            spare: vec![0; max_frame_bytes],
            wakeup: Arc::new(Event::new()?),
            flushed: Arc::new(stream.as_handle().try_clone_to_owned()?),
            peer_user: stream.peer_session_id().ok(),
            stream,
        })
    }

    /// Starts writing `bytes`. One writing is in progress at a time.
    ///
    /// # Errors
    ///
    /// Returns the error when the writing cannot start, as when the connection has ended.
    pub fn start_write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.writing = Some(IoContext::write(self.stream.as_handle(), bytes.to_vec())?);
        Ok(())
    }

    /// Starts reading what arrives next. One reading is in progress at a time.
    ///
    /// # Errors
    ///
    /// Returns the error when the reading cannot start, as when the connection has ended.
    pub fn start_read(&mut self) -> io::Result<()> {
        let buffer = std::mem::take(&mut self.spare);
        self.reading = Some(IoContext::read(self.stream.as_handle(), buffer)?);
        Ok(())
    }

    /// Waits until the writing or the reading in progress finishes, or the transport is woken; a
    /// finished writing or reading is reported before a wakeup. A writing finishes once the pipe
    /// holds what it writes. A reading that ends with no bytes is the end of the connection.
    ///
    /// # Panics
    ///
    /// Panics if the events of the transport cannot be waited for.
    pub fn wait(&mut self) -> TransportEvent {
        let mut events = Vec::new();
        if let Some(writing) = &self.writing {
            events.push((Woken::WriteDone, writing.event()));
        }
        if let Some(reading) = &self.reading {
            events.push((Woken::ReadDone, reading.event()));
        }
        events.push((Woken::Wakeup, &*self.wakeup));
        match wait_any(&events) {
            Woken::Wakeup => {
                self.wakeup.reset();
                TransportEvent::Wakeup
            }
            Woken::WriteDone => {
                let writing = self.writing.take().expect("a writing is in progress");
                TransportEvent::WriteDone(writing.finish().map(|_| ()))
            }
            Woken::ReadDone => {
                let reading = self.reading.take().expect("a reading is in progress");
                TransportEvent::ReadDone(reading.finish().and_then(|(buffer, read)| {
                    let bytes = buffer[..read].to_vec();
                    self.spare = buffer;
                    if read == 0 {
                        Err(io::ErrorKind::UnexpectedEof.into())
                    } else {
                        Ok(bytes)
                    }
                }))
            }
        }
    }

    /// What other threads wake `wait` with.
    #[must_use]
    pub fn waker(&self) -> Waker {
        Waker(Arc::clone(&self.wakeup))
    }

    /// What other threads wait with until the other end has taken what was written.
    #[must_use]
    pub fn flusher(&self) -> Flusher {
        Flusher(Arc::clone(&self.flushed))
    }

    /// The user the program at the other end runs as: the number of its sign-in session.
    ///
    /// # Errors
    ///
    /// Returns the error when the system did not say.
    pub fn peer_user(&self) -> io::Result<u32> {
        self.peer_user.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "the system did not say the session of the other end",
            )
        })
    }
}

/// Wakes the `wait` of a transport from another thread.
#[derive(Clone)]
pub struct Waker(Arc<Event>);

impl Waker {
    /// Has the transport's `wait` return, now or when it is called next.
    pub fn wake(&self) {
        self.0.set();
    }
}

/// Waits, from another thread, until the other end of a transport has taken what was written.
pub struct Flusher(Arc<OwnedHandle>);

impl Flusher {
    /// Waits until the other end has taken what was written before.
    pub fn flush(&self) {
        flush(self.0.as_handle());
    }
}

#[cfg(test)]
mod tests;
