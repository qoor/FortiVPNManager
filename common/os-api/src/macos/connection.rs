use std::ffi::{CStr, CString, c_char, c_void};
use std::io;
use std::ptr;
use std::slice;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

use block2::{DynBlock, RcBlock};

type Object = *mut c_void;

const LISTENER: u64 = 1 << 0;
const PRIVILEGED: u64 = 1 << 1;
const MESSAGE: &CStr = c"message";
/// How many messages a connection holds for `receive`, and how many connections a connection point
/// holds for `accept`. With that many held, no more are taken from the system until one is handed
/// on. The last of them is the one the handler waits to put into the queue.
const HELD: usize = 8;

// SAFETY: the declarations are those of <xpc/xpc.h>, with every XPC object as an untyped pointer.
unsafe extern "C" {
    static _xpc_type_connection: c_void;
    static _xpc_type_dictionary: c_void;

    fn xpc_connection_create_mach_service(
        name: *const c_char,
        queue: *mut c_void,
        flags: u64,
    ) -> Object;
    fn xpc_connection_set_event_handler(connection: Object, handler: &DynBlock<dyn Fn(Object)>);
    fn xpc_connection_resume(connection: Object);
    fn xpc_connection_cancel(connection: Object);
    fn xpc_connection_get_euid(connection: Object) -> u32;
    fn xpc_connection_send_message(connection: Object, message: Object);
    fn xpc_connection_send_barrier(connection: Object, barrier: &DynBlock<dyn Fn()>);
    fn xpc_dictionary_create(
        keys: *const *const c_char,
        values: *const Object,
        count: usize,
    ) -> Object;
    fn xpc_dictionary_set_data(
        dictionary: Object,
        key: *const c_char,
        bytes: *const c_void,
        length: usize,
    );
    fn xpc_dictionary_get_data(
        dictionary: Object,
        key: *const c_char,
        length: *mut usize,
    ) -> *const c_void;
    fn xpc_get_type(object: Object) -> *const c_void;
    fn xpc_retain(object: Object) -> Object;
    fn xpc_release(object: Object);
}

fn name_of(name: &str) -> CString {
    CString::new(name).expect("the name holds no NUL")
}

enum Event {
    Message(Vec<u8>),
    Unreadable,
    Closed,
}

/// The Helper's end of a connection point: the place apps connect to.
pub struct Listener {
    xpc: Object,
    accepted: Mutex<Receiver<Option<Connection>>>,
}

// SAFETY: XPC lets a connection be used from any thread, and the queue of accepted connections is
// read under a lock.
unsafe impl Send for Listener {}
// SAFETY: as above.
unsafe impl Sync for Listener {}

impl Listener {
    /// Opens the connection point `name`, a Mach service the system registered for this program.
    /// A message longer than `max_message_bytes` is not taken from a connection.
    ///
    /// # Errors
    ///
    /// Returns none. A name the system did not register for this program shows as an error of
    /// [`accept`](Self::accept).
    ///
    /// # Panics
    ///
    /// Panics if `name` holds a NUL.
    pub fn open(name: &str, max_message_bytes: usize) -> io::Result<Self> {
        let name = name_of(name);
        // SAFETY: `name` is a C string that lives through the call, and no queue is given. The
        // connection made is new, and its one reference passes to the listener.
        Ok(unsafe {
            Self::start(
                xpc_connection_create_mach_service(name.as_ptr(), ptr::null_mut(), LISTENER),
                max_message_bytes,
            )
        })
    }

    /// # Safety
    ///
    /// `listener` is a listener connection that was not resumed yet, and the caller's reference to
    /// it passes to the result.
    unsafe fn start(listener: Object, max_message_bytes: usize) -> Self {
        let (sender, accepted) = mpsc::sync_channel(HELD - 1);
        let handler = RcBlock::new(move |event: Object| {
            // SAFETY: XPC hands the handler an object that lives through the call.
            let accepted = if unsafe { xpc_get_type(event) } == &raw const _xpc_type_connection {
                // SAFETY: the event is a connection that was not resumed yet. The reference taken
                // here keeps it after the call and passes to the `Connection`.
                Some(unsafe { Connection::start(xpc_retain(event), max_message_bytes) })
            } else {
                None
            };
            let _ = sender.send(accepted);
        });
        // SAFETY: `listener` is a connection that was not resumed yet, and XPC copies the handler.
        unsafe {
            xpc_connection_set_event_handler(listener, &handler);
            xpc_connection_resume(listener);
        }
        Self {
            xpc: listener,
            accepted: Mutex::new(accepted),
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
    pub fn accept(&self) -> io::Result<Connection> {
        let accepted = self.accepted.lock().expect("no thread panicked in accept");
        match accepted.recv() {
            Ok(Some(connection)) => Ok(connection),
            Ok(None) | Err(_) => Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "the connection point takes no connections",
            )),
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: the connection is the one this holds a reference to, which is given up once.
        unsafe {
            xpc_connection_cancel(self.xpc);
            xpc_release(self.xpc);
        }
    }
}

/// One connection between an app and the Helper, over which whole messages go both ways.
/// Dropping it closes the connection once the other end has taken what was sent.
pub struct Connection {
    xpc: Object,
    arrived: Mutex<Arrived>,
    closed: Arc<AtomicBool>,
}

struct Arrived {
    events: Receiver<Event>,
    ended: bool,
}

// SAFETY: XPC lets a connection be used from any thread, and the queue of what arrived is read
// under a lock.
unsafe impl Send for Connection {}
// SAFETY: as above.
unsafe impl Sync for Connection {}

impl Connection {
    /// Connects to the connection point `name`, a Mach service of the system. A message longer
    /// than `max_message_bytes` is not taken from the connection.
    ///
    /// The connection is made when the first message is sent. A connection point that is not
    /// there shows as the end of the connection.
    ///
    /// # Errors
    ///
    /// Returns none.
    ///
    /// # Panics
    ///
    /// Panics if `name` holds a NUL.
    pub fn connect(name: &str, max_message_bytes: usize) -> io::Result<Self> {
        let name = name_of(name);
        // SAFETY: `name` is a C string that lives through the call, and no queue is given. The
        // connection made is new, and its one reference passes to the result.
        Ok(unsafe {
            Self::start(
                xpc_connection_create_mach_service(name.as_ptr(), ptr::null_mut(), PRIVILEGED),
                max_message_bytes,
            )
        })
    }

    /// # Safety
    ///
    /// `connection` is a connection that was not resumed yet, and the caller's reference to it
    /// passes to the result.
    unsafe fn start(connection: Object, max_message_bytes: usize) -> Self {
        let (sender, events) = mpsc::sync_channel(HELD - 1);
        let closed = Arc::new(AtomicBool::new(false));
        let seen_closed = Arc::clone(&closed);
        let handler = RcBlock::new(move |event: Object| {
            // SAFETY: XPC hands the handler an object that lives through the call.
            let event = if unsafe { xpc_get_type(event) } == &raw const _xpc_type_dictionary {
                let mut length = 0;
                // SAFETY: the event is a dictionary, the key is a C string, and `length` is a
                // place to write to.
                let bytes =
                    unsafe { xpc_dictionary_get_data(event, MESSAGE.as_ptr(), &raw mut length) };
                if bytes.is_null() || length > max_message_bytes {
                    Event::Unreadable
                } else {
                    // SAFETY: XPC gave `length` bytes at `bytes`, which live as long as the event.
                    let message = unsafe { slice::from_raw_parts(bytes.cast(), length) };
                    Event::Message(message.to_vec())
                }
            } else {
                seen_closed.store(true, Ordering::Release);
                Event::Closed
            };
            let _ = sender.send(event);
        });
        // SAFETY: `connection` is a connection that was not resumed yet, and XPC copies the
        // handler.
        unsafe {
            xpc_connection_set_event_handler(connection, &handler);
            xpc_connection_resume(connection);
        }
        Self {
            xpc: connection,
            arrived: Mutex::new(Arrived {
                events,
                ended: false,
            }),
            closed,
        }
    }

    /// Sends one message. A connection that holds as many messages as it takes, with none of them
    /// received, sends nothing more until one is received.
    ///
    /// # Errors
    ///
    /// Returns the error when the connection was seen to have ended.
    pub fn send(&self, message: &[u8]) -> io::Result<()> {
        if self.closed.load(Ordering::Acquire) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        // SAFETY: the dictionary is made here and given up here; XPC copies `message` into it and
        // keeps the dictionary as long as the sending needs it.
        unsafe {
            let dictionary = xpc_dictionary_create(ptr::null(), ptr::null(), 0);
            xpc_dictionary_set_data(
                dictionary,
                MESSAGE.as_ptr(),
                message.as_ptr().cast(),
                message.len(),
            );
            xpc_connection_send_message(self.xpc, dictionary);
            xpc_release(dictionary);
        }
        Ok(())
    }

    /// Waits until what was sent has left for the other end.
    pub fn flush(&self) {
        let (left, wait) = mpsc::channel();
        let barrier = RcBlock::new(move || {
            let _ = left.send(());
        });
        // SAFETY: the connection is the one this holds a reference to, and XPC copies the block,
        // which it runs once what was sent before has left.
        unsafe { xpc_connection_send_barrier(self.xpc, &barrier) };
        drop(barrier);
        let _ = wait.recv();
    }

    /// The user the program at the other end runs as: the number of the user.
    ///
    /// # Errors
    ///
    /// Returns none.
    pub fn peer_user(&self) -> io::Result<u32> {
        // SAFETY: the connection is the one this holds a reference to.
        Ok(unsafe { xpc_connection_get_euid(self.xpc) })
    }

    /// Waits for the next message. `None` is the end of the connection, and stays the answer from
    /// then on.
    ///
    /// # Errors
    ///
    /// Returns the error when what arrived is not a message, or is longer than the connection
    /// takes. The connection is of no use after that.
    ///
    /// # Panics
    ///
    /// Panics if a thread panicked while it waited here.
    pub fn receive(&self) -> io::Result<Option<Vec<u8>>> {
        let mut arrived = self.arrived.lock().expect("no thread panicked in receive");
        if arrived.ended {
            return Ok(None);
        }
        let event = arrived
            .events
            .recv()
            .expect("the end of the connection arrives last");
        match event {
            Event::Message(message) => Ok(Some(message)),
            Event::Unreadable => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "what arrived is not a message the connection takes",
            )),
            Event::Closed => {
                arrived.ended = true;
                Ok(None)
            }
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let connection = self.xpc;
        let close = RcBlock::new(move || {
            // SAFETY: the reference the `Connection` held passed to this block, which gives it up
            // once; nothing else uses the pointer after the `Connection` is gone.
            unsafe {
                xpc_connection_cancel(connection);
                xpc_release(connection);
            }
        });
        // SAFETY: the connection is the one this holds a reference to, and XPC copies the block,
        // which it runs once what was sent before has left.
        unsafe { xpc_connection_send_barrier(self.xpc, &close) };
    }
}

#[cfg(test)]
mod tests;
