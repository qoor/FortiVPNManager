use std::ffi::{CStr, c_char, c_void};
use std::mem::ManuallyDrop;
use std::ptr;
use std::slice;

use block2::{DynBlock, RcBlock};

type Object = *mut c_void;

const LISTENER: u64 = 1 << 0;
const PRIVILEGED: u64 = 1 << 1;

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

#[cfg(feature = "test-support")]
// SAFETY: the declarations are those of <xpc/xpc.h>, with every XPC object as an untyped pointer.
unsafe extern "C" {
    fn xpc_connection_create(name: *const c_char, queue: *mut c_void) -> Object;
    fn xpc_connection_create_from_endpoint(endpoint: Object) -> Object;
    fn xpc_endpoint_create(connection: Object) -> Object;
}

/// A started peer connection: one that sends and receives messages. Cloning takes another
/// reference and dropping gives it up, so whatever holds one keeps the connection alive.
pub struct XpcConnection(Object);

// SAFETY: XPC lets a connection be used from any thread.
unsafe impl Send for XpcConnection {}
// SAFETY: as above.
unsafe impl Sync for XpcConnection {}

/// A peer connection that is not started yet: one this program created, or one a listener
/// connection received.
///
/// Dropping one a listener connection received turns it down. Dropping one this program created
/// leaves the connection as it is, never released: releasing a connection that was never started
/// is undefined.
pub struct InactiveXpcConnection {
    connection: Object,
    /// Whether a listener connection received it, rather than this program creating it.
    received: bool,
}

/// A started listener connection: the place peer connections arrive at. Dropping it gives up the
/// reference it holds.
pub struct XpcListenerConnection(Object);

// SAFETY: XPC lets a connection be used from any thread.
unsafe impl Send for XpcListenerConnection {}
// SAFETY: as above.
unsafe impl Sync for XpcListenerConnection {}

/// A listener connection this program created, not started yet. Dropping it leaves the connection
/// as it is, never released: releasing a connection that was never started is undefined.
pub struct InactiveXpcListenerConnection(Object);

/// What lets a program connect to a listener connection without a name.
#[cfg(feature = "test-support")]
pub struct XpcEndpoint(Object);

/// An XPC dictionary: values under C string keys.
pub struct XpcDictionary(Object);

/// What the event handler of a connection is given.
pub enum XpcEvent<'event> {
    /// A message.
    Message(&'event XpcDictionary),
    /// A peer connection a listener connection received.
    Connection(InactiveXpcConnection),
    /// An error: the connection ended or was cancelled, or the listener connection takes no more
    /// connections.
    Error,
}

impl XpcConnection {
    /// A connection to the Mach service `name`. `privileged` looks the name up among the services
    /// of the system rather than of the user.
    #[must_use]
    pub fn create_mach_service(name: &CStr, privileged: bool) -> InactiveXpcConnection {
        let flags = if privileged { PRIVILEGED } else { 0 };
        // SAFETY: `name` is a C string that lives through the call, and no queue is given. The
        // connection made is new, and its one reference passes to the result.
        let connection =
            unsafe { xpc_connection_create_mach_service(name.as_ptr(), ptr::null_mut(), flags) };
        InactiveXpcConnection {
            connection,
            received: false,
        }
    }

    /// A connection to the listener connection of `endpoint`.
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn create_from_endpoint(endpoint: &XpcEndpoint) -> InactiveXpcConnection {
        // SAFETY: the endpoint is one `endpoint` holds a reference to; the connection made is new,
        // and its one reference passes to the result.
        let connection = unsafe { xpc_connection_create_from_endpoint(endpoint.0) };
        InactiveXpcConnection {
            connection,
            received: false,
        }
    }

    /// Cancels the connection: it sends and receives nothing more.
    pub fn cancel(&self) {
        // SAFETY: the connection is one this holds a reference to.
        unsafe { xpc_connection_cancel(self.0) };
    }

    /// Sends `message`.
    pub fn send_message(&self, message: &XpcDictionary) {
        // SAFETY: the connection and the dictionary are ones this and `message` hold references
        // to; XPC copies the dictionary.
        unsafe { xpc_connection_send_message(self.0, message.0) };
    }

    /// Has `barrier` run once every message sent before has left the send queue, or the
    /// connection ended.
    pub fn send_barrier(&self, barrier: impl Fn() + Send + Sync + 'static) {
        let block = RcBlock::new(barrier);
        // SAFETY: the connection is one this holds a reference to, and XPC copies the block.
        unsafe { xpc_connection_send_barrier(self.0, &block) };
    }

    /// The effective user ID of the program at the other end.
    #[must_use]
    pub fn euid(&self) -> u32 {
        // SAFETY: the connection is one this holds a reference to.
        unsafe { xpc_connection_get_euid(self.0) }
    }
}

impl Clone for XpcConnection {
    fn clone(&self) -> Self {
        // SAFETY: the connection is one this holds a reference to; the clone holds its own.
        unsafe { xpc_retain(self.0) };
        Self(self.0)
    }
}

impl Drop for XpcConnection {
    fn drop(&mut self) {
        // SAFETY: the reference this holds, to a started connection, given up once.
        unsafe { xpc_release(self.0) };
    }
}

impl InactiveXpcConnection {
    /// Starts the connection, with `handler` given every event of it from now on.
    pub fn activate(self, handler: impl Fn(XpcEvent<'_>) + Send + Sync + 'static) -> XpcConnection {
        let connection = ManuallyDrop::new(self).connection;
        // SAFETY: the connection is one this held a reference to, not started yet; the reference
        // passes to the result.
        unsafe { start(connection, handler) };
        XpcConnection(connection)
    }
}

impl Drop for InactiveXpcConnection {
    fn drop(&mut self) {
        if self.received {
            // SAFETY: the connection is one a listener connection received, not started, and this
            // holds a reference to it, given up once after the connection is turned down.
            unsafe {
                xpc_connection_cancel(self.connection);
                xpc_release(self.connection);
            }
        }
    }
}

impl XpcListenerConnection {
    /// The listener connection of the Mach service `name` the system registered for this program.
    #[must_use]
    pub fn create_mach_service(name: &CStr) -> InactiveXpcListenerConnection {
        // SAFETY: as in `XpcConnection::create_mach_service`.
        InactiveXpcListenerConnection(unsafe {
            xpc_connection_create_mach_service(name.as_ptr(), ptr::null_mut(), LISTENER)
        })
    }

    /// A listener connection without a name, which programs connect to through its endpoint.
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn create() -> InactiveXpcListenerConnection {
        // SAFETY: no name and no queue are given; the connection made is new, and its one
        // reference passes to the result.
        InactiveXpcListenerConnection(unsafe {
            xpc_connection_create(ptr::null(), ptr::null_mut())
        })
    }

    /// Cancels the listener connection: it takes no more connections.
    pub fn cancel(&self) {
        // SAFETY: the connection is one this holds a reference to.
        unsafe { xpc_connection_cancel(self.0) };
    }
}

impl Drop for XpcListenerConnection {
    fn drop(&mut self) {
        // SAFETY: the reference this holds, to a started connection, given up once.
        unsafe { xpc_release(self.0) };
    }
}

impl InactiveXpcListenerConnection {
    /// Starts the listener connection, with `handler` given every event of it from now on.
    pub fn activate(
        self,
        handler: impl Fn(XpcEvent<'_>) + Send + Sync + 'static,
    ) -> XpcListenerConnection {
        // SAFETY: the connection is one this held a reference to, not started yet; the reference
        // passes to the result.
        unsafe { start(self.0, handler) };
        XpcListenerConnection(self.0)
    }
}

#[cfg(feature = "test-support")]
impl XpcEndpoint {
    /// The endpoint of `listener`.
    #[must_use]
    pub fn create(listener: &XpcListenerConnection) -> Self {
        // SAFETY: the connection is one `listener` holds a reference to, which this program
        // created; the endpoint made is new, and its one reference passes to the result.
        Self(unsafe { xpc_endpoint_create(listener.0) })
    }
}

#[cfg(feature = "test-support")]
impl Drop for XpcEndpoint {
    fn drop(&mut self) {
        // SAFETY: the reference this holds, given up once.
        unsafe { xpc_release(self.0) };
    }
}

impl XpcDictionary {
    /// An empty dictionary.
    #[must_use]
    pub fn create() -> Self {
        // SAFETY: no keys and no values are given, with a count of 0; the dictionary made is new,
        // and its one reference passes to the result.
        Self(unsafe { xpc_dictionary_create(ptr::null(), ptr::null(), 0) })
    }

    /// Puts a copy of `bytes` under `key`.
    pub fn set_data(&mut self, key: &CStr, bytes: &[u8]) {
        // SAFETY: the dictionary is one this holds a reference to, the key is a C string, and
        // `bytes` holds `bytes.len()` bytes, which XPC copies.
        unsafe {
            xpc_dictionary_set_data(self.0, key.as_ptr(), bytes.as_ptr().cast(), bytes.len());
        }
    }

    /// The bytes under `key`; none when there are none there.
    #[must_use]
    pub fn get_data(&self, key: &CStr) -> Option<&[u8]> {
        let mut length = 0;
        // SAFETY: the dictionary is one this holds a reference to, the key is a C string, and
        // `length` is a place to write to.
        let bytes = unsafe { xpc_dictionary_get_data(self.0, key.as_ptr(), &raw mut length) };
        // SAFETY: XPC gave `length` bytes at `bytes`, which live as long as the dictionary, which
        // is not changed while they are borrowed.
        (!bytes.is_null()).then(|| unsafe { slice::from_raw_parts(bytes.cast(), length) })
    }
}

impl Drop for XpcDictionary {
    fn drop(&mut self) {
        // SAFETY: the reference this holds, given up once.
        unsafe { xpc_release(self.0) };
    }
}

/// Has `handler` given every event of `connection`, and starts the connection.
///
/// # Safety
///
/// `connection` is a connection the caller holds a reference to, not started yet.
unsafe fn start(connection: Object, handler: impl Fn(XpcEvent<'_>) + Send + Sync + 'static) {
    let block = RcBlock::new(move |object: Object| {
        // SAFETY: XPC hands the handler an object that lives through the call.
        let kind = unsafe { xpc_get_type(object) };
        if kind == &raw const _xpc_type_dictionary {
            let message = ManuallyDrop::new(XpcDictionary(object));
            handler(XpcEvent::Message(&message));
        } else if kind == &raw const _xpc_type_connection {
            // SAFETY: the object is a connection; the reference taken here passes to the result
            // and keeps it after the call.
            let connection = unsafe { xpc_retain(object) };
            handler(XpcEvent::Connection(InactiveXpcConnection {
                connection,
                received: true,
            }));
        } else {
            handler(XpcEvent::Error);
        }
    });
    // SAFETY: the caller holds a reference to the connection, and XPC copies the handler.
    unsafe {
        xpc_connection_set_event_handler(connection, &block);
        xpc_connection_resume(connection);
    }
}
