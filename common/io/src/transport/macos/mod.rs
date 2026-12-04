mod connection;
mod listener;

use std::io;

use super::{Transport, TransportEvent};
use crate::IoLoop;

impl Transport for IoLoop {
    type Listener = listener::Listener;
    type Connection = connection::Connection;
    type Waker = connection::Waker;
    type Flusher = connection::Flusher;

    fn open(name: &str, max_frame_bytes: usize) -> io::Result<listener::Listener> {
        Ok(listener::open(name, max_frame_bytes))
    }

    fn accept(listener: &listener::Listener) -> io::Result<connection::Connection> {
        listener::accept(listener)
    }

    fn connect(name: &str, max_frame_bytes: usize) -> io::Result<connection::Connection> {
        Ok(connection::connect(name, max_frame_bytes))
    }

    fn start_write(connection: &mut connection::Connection, bytes: &[u8]) -> io::Result<()> {
        connection::start_write(connection, bytes);
        Ok(())
    }

    fn start_read(connection: &mut connection::Connection) -> io::Result<()> {
        connection::start_read(connection);
        Ok(())
    }

    fn wait(connection: &mut connection::Connection) -> TransportEvent {
        connection::wait(connection)
    }

    fn waker(connection: &connection::Connection) -> connection::Waker {
        connection::waker(connection)
    }

    fn wake(waker: &connection::Waker) {
        connection::wake(waker);
    }

    fn flusher(connection: &connection::Connection) -> connection::Flusher {
        connection::flusher(connection)
    }

    fn flush(flusher: &connection::Flusher) {
        connection::flush(flusher);
    }

    fn close(connection: connection::Connection) {
        connection::close(connection);
    }

    fn peer(connection: &connection::Connection) -> io::Result<u32> {
        Ok(connection::peer(connection))
    }

    #[cfg(test)]
    fn open_for_tests(max_frame_bytes: usize) -> io::Result<listener::Listener> {
        Ok(listener::open_for_tests(max_frame_bytes))
    }

    #[cfg(test)]
    fn connect_for_tests(listener: &listener::Listener) -> io::Result<connection::Connection> {
        Ok(listener::connect_for_tests(listener))
    }
}
