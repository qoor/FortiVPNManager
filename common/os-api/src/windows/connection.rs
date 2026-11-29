use std::io::{self, Read, Write};
use std::sync::Mutex;

use interprocess::os::windows::named_pipe::{
    DuplexPipeStream, PipeListener, PipeListenerOptions, PipeMode, RecvPipeStream, SendPipeStream,
    pipe_mode,
};
use interprocess::os::windows::security_descriptor::SecurityDescriptor;
use widestring::{U16CStr, u16cstr};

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
    max_message_bytes: usize,
}

impl Listener {
    /// Opens the connection point `name`, a named pipe. A message longer than `max_message_bytes`
    /// is not taken from a connection.
    ///
    /// # Errors
    ///
    /// Returns the error when the pipe cannot be created, as when one of that name is there
    /// already.
    ///
    /// # Panics
    ///
    /// Panics if `name` holds a NUL.
    pub fn open(name: &str, max_message_bytes: usize) -> io::Result<Self> {
        Self::open_for(name, ACCESS, max_message_bytes)
    }

    fn open_for(name: &str, access: &U16CStr, max_message_bytes: usize) -> io::Result<Self> {
        let pipe = PipeListenerOptions::new()
            .path(path_of(name).as_str())
            .mode(PipeMode::Bytes)
            .security_descriptor(Some(SecurityDescriptor::deserialize(access)?))
            .create_duplex::<pipe_mode::Bytes>()?;
        Ok(Self {
            pipe,
            max_message_bytes,
        })
    }

    /// Waits for the next connection.
    ///
    /// # Errors
    ///
    /// Returns the error when the pipe cannot take the connection.
    pub fn accept(&self) -> io::Result<Connection> {
        Ok(Connection::start(
            self.pipe.accept()?,
            self.max_message_bytes,
        ))
    }
}

/// One connection between an app and the Helper, over which whole messages go both ways.
pub struct Connection {
    receiver: Mutex<RecvPipeStream<pipe_mode::Bytes>>,
    sender: Mutex<SendPipeStream<pipe_mode::Bytes>>,
    max_message_bytes: usize,
}

impl Connection {
    /// Connects to the connection point `name`, a named pipe. A message longer than
    /// `max_message_bytes` is not taken from the connection.
    ///
    /// # Errors
    ///
    /// Returns the error when the pipe cannot be opened, as when it is not there.
    ///
    /// # Panics
    ///
    /// Panics if `name` holds a NUL.
    pub fn connect(name: &str, max_message_bytes: usize) -> io::Result<Self> {
        let stream = DuplexPipeStream::connect_by_path(path_of(name).as_str())?;
        Ok(Self::start(stream, max_message_bytes))
    }

    fn start(stream: DuplexPipeStream<pipe_mode::Bytes>, max_message_bytes: usize) -> Self {
        let (receiver, sender) = stream.split();
        Self {
            receiver: Mutex::new(receiver),
            sender: Mutex::new(sender),
            max_message_bytes,
        }
    }

    /// Sends one message.
    ///
    /// # Errors
    ///
    /// Returns the error when the message is 4 GiB or longer, or cannot be written, as when the
    /// connection has ended.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked while it sent here.
    pub fn send(&self, message: &[u8]) -> io::Result<()> {
        let length = u32::try_from(message.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "the message is too long"))?;
        let mut frame = Vec::with_capacity(4 + message.len());
        frame.extend_from_slice(&length.to_be_bytes());
        frame.extend_from_slice(message);
        let mut sender = self.sender.lock().expect("no thread panicked in send");
        sender.write_all(&frame)
    }

    /// Waits until the other end has taken what was sent.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked while it sent here.
    pub fn flush(&self) {
        let sender = self.sender.lock().expect("no thread panicked in send");
        let _ = sender.flush();
    }

    /// The user the program at the other end runs as: the number of its sign-in session.
    ///
    /// # Errors
    ///
    /// Returns the error when the system does not say, as when the connection has ended.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked while it sent here.
    pub fn peer_user(&self) -> io::Result<u32> {
        self.sender
            .lock()
            .expect("no thread panicked in send")
            .peer_session_id()
    }

    /// Waits for the next message. `None` is the end of the connection, and stays the answer from
    /// then on.
    ///
    /// # Errors
    ///
    /// Returns the error when what arrived is longer than the connection takes, or cannot be
    /// read. The connection is of no use after that.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked while it waited here.
    pub fn receive(&self) -> io::Result<Option<Vec<u8>>> {
        let mut receiver = self.receiver.lock().expect("no thread panicked in receive");
        let mut length = [0; 4];
        if !read(&mut *receiver, &mut length)? {
            return Ok(None);
        }
        let length = usize::try_from(u32::from_be_bytes(length))
            .ok()
            .filter(|length| *length <= self.max_message_bytes)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "what arrived is not a message the connection takes",
                )
            })?;
        let mut message = vec![0; length];
        if !read(&mut *receiver, &mut message)? {
            return Ok(None);
        }
        Ok(Some(message))
    }
}

/// Fills `buffer`, or says that the connection ended first.
fn read(reader: &mut impl Read, buffer: &mut [u8]) -> io::Result<bool> {
    match reader.read_exact(buffer) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests;
