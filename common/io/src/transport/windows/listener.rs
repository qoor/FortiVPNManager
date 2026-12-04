use std::io;

use interprocess::os::windows::named_pipe::{
    PipeListener, PipeListenerOptions, PipeMode, pipe_mode,
};
use interprocess::os::windows::security_descriptor::SecurityDescriptor;
use widestring::{U16CStr, u16cstr};

use super::connection::{self, Connection, path_of};

/// Who may do what with a connection point, in SDDL: the system account anything, and every account
/// signed in to this PC reading and writing, without opening a connection point of the same name.
const ACCESS: &U16CStr = u16cstr!("D:P(A;;GA;;;SY)(A;;0x12019b;;;AU)");

/// The Helper's end of a connection point: the place apps connect to.
pub struct Listener {
    pipe: PipeListener<pipe_mode::Bytes, pipe_mode::Bytes>,
    max_frame_bytes: usize,
    #[cfg(test)]
    pub(super) name: String,
}

/// Opens the connection point `name`, a named pipe that holds `max_frame_bytes` each way.
///
/// # Errors
///
/// Returns the error when the pipe cannot be created, as when one of that name is there already.
///
/// # Panics
///
/// Panics if `name` holds a NUL.
pub(super) fn open(name: &str, max_frame_bytes: usize) -> io::Result<Listener> {
    open_for(name, ACCESS, max_frame_bytes)
}

fn open_for(name: &str, access: &U16CStr, max_frame_bytes: usize) -> io::Result<Listener> {
    let buffer = u32::try_from(max_frame_bytes).expect("the pipe's buffer fits in 4 GiB");
    let pipe = PipeListenerOptions::new()
        .path(path_of(name).as_str())
        .mode(PipeMode::Bytes)
        .input_buffer_size_hint(buffer)
        .output_buffer_size_hint(buffer)
        .security_descriptor(Some(SecurityDescriptor::deserialize(access)?))
        .create_duplex::<pipe_mode::Bytes>()?;
    Ok(Listener {
        pipe,
        max_frame_bytes,
        #[cfg(test)]
        name: name.to_owned(),
    })
}

/// Waits for the next connection.
///
/// # Errors
///
/// Returns the error when the pipe cannot take the connection.
pub(super) fn accept(listener: &Listener) -> io::Result<Connection> {
    connection::start(listener.pipe.accept()?, listener.max_frame_bytes)
}

/// A connection point of a name of its own that the account this runs as can take connections at,
/// and connect to.
///
/// # Errors
///
/// Returns the error when the pipe cannot be created.
#[cfg(test)]
pub(super) fn open_for_tests(max_frame_bytes: usize) -> io::Result<Listener> {
    use std::sync::atomic::{AtomicU32, Ordering};
    /// As `ACCESS`, and the account the tests run as may also take more than one connection.
    const TEST_ACCESS: &U16CStr = u16cstr!("D:P(A;;GA;;;SY)(A;;GA;;;OW)(A;;0x12019b;;;AU)");
    static OPENED: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        "fvm-io-test-{}-{}",
        std::process::id(),
        OPENED.fetch_add(1, Ordering::Relaxed)
    );
    open_for(&name, TEST_ACCESS, max_frame_bytes)
}

/// A connection to `listener`.
///
/// # Errors
///
/// Returns the error when the pipe cannot be opened.
#[cfg(test)]
pub(super) fn connect_for_tests(listener: &Listener) -> io::Result<Connection> {
    connection::connect(&listener.name, listener.max_frame_bytes)
}
