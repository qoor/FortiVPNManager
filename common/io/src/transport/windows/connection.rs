use std::io;
use std::mem;
use std::os::windows::io::{AsHandle, OwnedHandle};
use std::sync::{Arc, Weak};

use fvm_common_os_api::pipe::{Event, Overlapped, flush_file_buffers, wait_for_multiple_objects};
use interprocess::os::windows::named_pipe::{DuplexPipeStream, pipe_mode};

use crate::transport::TransportEvent;

pub(super) fn path_of(name: &str) -> String {
    assert!(!name.contains('\0'), "the name holds no NUL");
    format!(r"\\.\pipe\{name}")
}

/// One connection between an app and the Helper.
pub struct Connection {
    writing: Option<Overlapped>,
    reading: Option<Overlapped>,
    /// The buffer the next reading takes, while no reading is in progress.
    spare: Vec<u8>,
    wakeup: Arc<Event>,
    /// A copy of the pipe's handle that readings and writings use, and flushers while it is open.
    pipe: Arc<OwnedHandle>,
    /// The sign-in session of the program at the other end, when the system said.
    peer: Option<u32>,
    /// The pipe as it was opened, held until the connection is dropped.
    _stream: DuplexPipeStream<pipe_mode::Bytes>,
}

/// What woke `wait`.
#[derive(Clone, Copy)]
enum Woken {
    Wakeup,
    WriteDone,
    ReadDone,
}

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
pub(super) fn connect(name: &str, max_frame_bytes: usize) -> io::Result<Connection> {
    start(
        DuplexPipeStream::connect_by_path(path_of(name).as_str())?,
        max_frame_bytes,
    )
}

pub(super) fn start(
    stream: DuplexPipeStream<pipe_mode::Bytes>,
    max_frame_bytes: usize,
) -> io::Result<Connection> {
    Ok(Connection {
        writing: None,
        reading: None,
        spare: vec![0; max_frame_bytes],
        wakeup: Arc::new(Event::create()?),
        pipe: Arc::new(stream.as_handle().try_clone_to_owned()?),
        peer: stream.peer_session_id().ok(),
        _stream: stream,
    })
}

/// Starts writing `bytes`.
///
/// # Errors
///
/// Returns the error when the writing cannot start, as when the connection has ended.
pub(super) fn start_write(connection: &mut Connection, bytes: &[u8]) -> io::Result<()> {
    connection.writing = Some(Overlapped::write_file(
        Arc::clone(&connection.pipe),
        bytes.to_vec(),
    )?);
    Ok(())
}

/// Starts reading what arrives next.
///
/// # Errors
///
/// Returns the error when the reading cannot start, as when the connection has ended.
pub(super) fn start_read(connection: &mut Connection) -> io::Result<()> {
    let buffer = mem::take(&mut connection.spare);
    connection.reading = Some(Overlapped::read_file(Arc::clone(&connection.pipe), buffer)?);
    Ok(())
}

/// Waits until the writing or the reading in progress finishes, or the connection is woken. A
/// writing finishes once the pipe holds what it writes. A reading that ends with no bytes is the
/// end of the connection.
///
/// # Panics
///
/// Panics if the events of the connection cannot be waited for.
pub(super) fn wait(connection: &mut Connection) -> TransportEvent {
    let mut events = Vec::new();
    if let Some(writing) = &connection.writing {
        events.push((Woken::WriteDone, writing.event()));
    }
    if let Some(reading) = &connection.reading {
        events.push((Woken::ReadDone, reading.event()));
    }
    events.push((Woken::Wakeup, connection.wakeup.as_handle()));
    match wait_for_multiple_objects(&events).expect("waiting for events that are open succeeds") {
        Woken::Wakeup => {
            connection.wakeup.reset();
            TransportEvent::Wakeup
        }
        Woken::WriteDone => {
            let writing = connection.writing.take().expect("a writing is in progress");
            TransportEvent::WriteDone(writing.overlapped_result().map(|_| ()))
        }
        Woken::ReadDone => {
            let reading = connection.reading.take().expect("a reading is in progress");
            TransportEvent::ReadDone(reading.overlapped_result().and_then(|(buffer, read)| {
                let bytes = buffer[..read].to_vec();
                connection.spare = buffer;
                if read == 0 {
                    Err(io::ErrorKind::UnexpectedEof.into())
                } else {
                    Ok(bytes)
                }
            }))
        }
    }
}

pub(super) fn waker(connection: &Connection) -> Waker {
    Waker(Arc::clone(&connection.wakeup))
}

/// Has the connection's `wait` return, now or when it is called next.
pub(super) fn wake(waker: &Waker) {
    waker.0.set();
}

pub(super) fn flusher(connection: &Connection) -> Flusher {
    Flusher(Arc::downgrade(&connection.pipe))
}

/// Waits until the other end has taken what was written before. A connection that was closed has
/// nothing to wait for.
pub(super) fn flush(flusher: &Flusher) {
    if let Some(pipe) = flusher.0.upgrade() {
        let _ = flush_file_buffers(pipe.as_handle());
    }
}

pub(super) fn close(connection: Connection) {
    drop(connection);
}

/// The user the program at the other end runs as: the number of its sign-in session.
///
/// # Errors
///
/// Returns the error when the system did not say.
pub(super) fn peer(connection: &Connection) -> io::Result<u32> {
    connection.peer.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "the system did not say the session of the other end",
        )
    })
}

/// Wakes the `wait` of a connection from another thread.
#[derive(Clone)]
pub struct Waker(Arc<Event>);

/// Waits, from another thread, until the other end of a connection has taken what was written. It
/// does not keep the pipe open: closing the connection closes the pipe.
pub struct Flusher(Weak<OwnedHandle>);

#[cfg(test)]
mod tests;
