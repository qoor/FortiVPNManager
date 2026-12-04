#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::io;

/// What finished, as `wait` reports it.
pub enum TransportEvent {
    /// The connection was woken.
    Wakeup,
    WriteDone(io::Result<()>),
    /// What arrived: bytes in any split.
    ReadDone(io::Result<Vec<u8>>),
}

/// What the I/O loop asks of the OS to carry bytes between an app and the Helper: the Helper's
/// connection point, the connections, and the waking and flushing of a connection from other
/// threads.
pub trait Transport {
    /// The Helper's end of a connection point: the place apps connect to.
    type Listener: Send;
    /// One connection between an app and the Helper, carrying bytes both ways. A writing and a
    /// reading can be in progress at once.
    type Connection: Send;
    /// What wakes the `wait` of a connection from another thread.
    type Waker: Send + Sync;
    /// What waits, from another thread, until what a connection wrote is passed to the other end.
    type Flusher: Send + Sync;

    /// Opens the connection point `name`, for connections that carry `max_frame_bytes` at once at
    /// most.
    ///
    /// # Errors
    ///
    /// Returns the error when the connection point cannot be opened.
    fn open(name: &str, max_frame_bytes: usize) -> io::Result<Self::Listener>;

    /// Waits for the next connection.
    ///
    /// # Errors
    ///
    /// Returns the error when the connection point cannot take connections.
    fn accept(listener: &Self::Listener) -> io::Result<Self::Connection>;

    /// Connects to the connection point `name`, for a connection that carries `max_frame_bytes` at
    /// once at most.
    ///
    /// # Errors
    ///
    /// Returns the error when the connection cannot be made.
    fn connect(name: &str, max_frame_bytes: usize) -> io::Result<Self::Connection>;

    /// Starts writing `bytes`. One writing is in progress at a time.
    ///
    /// # Errors
    ///
    /// Returns the error when the writing cannot start.
    fn start_write(connection: &mut Self::Connection, bytes: &[u8]) -> io::Result<()>;

    /// Starts reading what arrives next. One reading is in progress at a time.
    ///
    /// # Errors
    ///
    /// Returns the error when the reading cannot start.
    fn start_read(connection: &mut Self::Connection) -> io::Result<()>;

    /// Waits until the writing or the reading in progress finishes, or the connection is woken; a
    /// finished writing or reading is reported before a wakeup.
    fn wait(connection: &mut Self::Connection) -> TransportEvent;

    /// What other threads wake `wait` with.
    fn waker(connection: &Self::Connection) -> Self::Waker;

    /// Has the `wait` of the connection of `waker` return, now or when it is called next.
    fn wake(waker: &Self::Waker);

    /// What other threads wait with until what was written is passed to the other end.
    fn flusher(connection: &Self::Connection) -> Self::Flusher;

    /// Waits until what the connection of `flusher` wrote before is passed to the other end.
    fn flush(flusher: &Self::Flusher);

    /// Closes the connection.
    fn close(connection: Self::Connection);

    /// The user the program at the other end runs as.
    ///
    /// # Errors
    ///
    /// Returns the error when the system did not say.
    fn peer(connection: &Self::Connection) -> io::Result<u32>;

    /// A connection point that the tests can take connections at, and connect to.
    ///
    /// # Errors
    ///
    /// Returns the error when the connection point cannot be opened.
    #[cfg(test)]
    fn open_for_tests(max_frame_bytes: usize) -> io::Result<Self::Listener>;

    /// A connection to `listener`.
    ///
    /// # Errors
    ///
    /// Returns the error when the connection cannot be made.
    #[cfg(test)]
    fn connect_for_tests(listener: &Self::Listener) -> io::Result<Self::Connection>;
}
