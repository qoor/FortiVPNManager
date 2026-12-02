use std::ffi::{CStr, c_char, c_void};
use std::ptr;
use std::slice;

use block2::{DynBlock, RcBlock};

type Object = *mut c_void;

const LISTENER: u64 = 1 << 0;
const PRIVILEGED: u64 = 1 << 1;
/// The key a message's data goes under in the dictionary sent.
const MESSAGE: &CStr = c"message";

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

#[cfg(any(test, feature = "test-support"))]
// SAFETY: the declarations are those of <xpc/xpc.h>, with every XPC object as an untyped pointer.
unsafe extern "C" {
    fn xpc_connection_create(name: *const c_char, queue: *mut c_void) -> Object;
    fn xpc_connection_create_from_endpoint(endpoint: Object) -> Object;
    fn xpc_endpoint_create(connection: Object) -> Object;
}

/// A reference to an XPC connection. Cloning takes another reference and dropping gives it up, so
/// whatever holds one keeps the connection alive.
pub(crate) struct XpcConnection(Object);

// SAFETY: XPC lets a connection be used from any thread.
unsafe impl Send for XpcConnection {}
// SAFETY: as above.
unsafe impl Sync for XpcConnection {}

/// What the event handler of a connection is given.
pub(crate) enum XpcEvent<'event> {
    /// A message, with its data under the message key when it has some.
    Message(Option<&'event [u8]>),
    /// A connection a connection point took, not resumed yet.
    Connection(XpcConnection),
    /// The connection ended or was cancelled, or the connection point takes no more connections.
    Ended,
}

impl XpcConnection {
    /// A connection to the Mach service `name` of the system, not resumed yet.
    pub(crate) fn to_service(name: &CStr) -> Self {
        // SAFETY: `name` is a C string that lives through the call, and no queue is given. The
        // connection made is new, and its one reference passes to the result.
        Self(unsafe {
            xpc_connection_create_mach_service(name.as_ptr(), ptr::null_mut(), PRIVILEGED)
        })
    }

    /// The connection point of the Mach service `name` the system registered for this program,
    /// not resumed yet.
    pub(crate) fn service_point(name: &CStr) -> Self {
        // SAFETY: as in `to_service`.
        Self(unsafe {
            xpc_connection_create_mach_service(name.as_ptr(), ptr::null_mut(), LISTENER)
        })
    }

    /// Has `handler` given every event of the connection, from when it is resumed.
    pub(crate) fn set_event_handler(&self, handler: impl Fn(XpcEvent<'_>) + Send + Sync + 'static) {
        let block = RcBlock::new(move |object: Object| {
            // SAFETY: XPC hands the handler an object that lives through the call.
            let kind = unsafe { xpc_get_type(object) };
            if kind == &raw const _xpc_type_dictionary {
                let mut length = 0;
                // SAFETY: the object is a dictionary, the key is a C string, and `length` is a
                // place to write to.
                let bytes =
                    unsafe { xpc_dictionary_get_data(object, MESSAGE.as_ptr(), &raw mut length) };
                // SAFETY: XPC gave `length` bytes at `bytes`, which live as long as the object,
                // through the handler's call.
                let data = (!bytes.is_null())
                    .then(|| unsafe { slice::from_raw_parts(bytes.cast(), length) });
                handler(XpcEvent::Message(data));
            } else if kind == &raw const _xpc_type_connection {
                // SAFETY: the object is a connection; the reference taken here passes to the
                // result and keeps it after the call.
                handler(XpcEvent::Connection(Self(unsafe { xpc_retain(object) })));
            } else {
                handler(XpcEvent::Ended);
            }
        });
        // SAFETY: the connection is one this holds a reference to, and XPC copies the handler.
        unsafe { xpc_connection_set_event_handler(self.0, &block) };
    }

    pub(crate) fn resume(&self) {
        // SAFETY: the connection is one this holds a reference to.
        unsafe { xpc_connection_resume(self.0) };
    }

    pub(crate) fn cancel(&self) {
        // SAFETY: as above.
        unsafe { xpc_connection_cancel(self.0) };
    }

    /// Sends `data` under the message key.
    pub(crate) fn send(&self, data: &[u8]) {
        // SAFETY: the dictionary is made here and given up here; XPC copies `data` into it and
        // keeps the dictionary as long as the sending needs it.
        unsafe {
            let dictionary = xpc_dictionary_create(ptr::null(), ptr::null(), 0);
            xpc_dictionary_set_data(
                dictionary,
                MESSAGE.as_ptr(),
                data.as_ptr().cast(),
                data.len(),
            );
            xpc_connection_send_message(self.0, dictionary);
            xpc_release(dictionary);
        }
    }

    /// Has `block` run once every message sent before has left the send queue, or the connection
    /// ended.
    pub(crate) fn send_barrier(&self, block: impl Fn() + Send + Sync + 'static) {
        let block = RcBlock::new(block);
        // SAFETY: the connection is one this holds a reference to, and XPC copies the block.
        unsafe { xpc_connection_send_barrier(self.0, &block) };
    }

    /// The user the program at the other end runs as: the number of the user.
    pub(crate) fn peer_user(&self) -> u32 {
        // SAFETY: the connection is one this holds a reference to.
        unsafe { xpc_connection_get_euid(self.0) }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl XpcConnection {
    /// A connection point without a name, as the system makes them for a registered name, not
    /// resumed yet.
    pub(crate) fn anonymous_point() -> Self {
        // SAFETY: no name and no queue are given; the connection made is new, and its one
        // reference passes to the result.
        Self(unsafe { xpc_connection_create(ptr::null(), ptr::null_mut()) })
    }

    /// A connection to `point`, not resumed yet.
    pub(crate) fn to_point(point: &Self) -> Self {
        // SAFETY: the point is one `point` holds a reference to; the endpoint made is given up
        // here, and the connection made is new, its one reference passing to the result.
        unsafe {
            let endpoint = xpc_endpoint_create(point.0);
            let connection = xpc_connection_create_from_endpoint(endpoint);
            xpc_release(endpoint);
            Self(connection)
        }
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
        // SAFETY: the reference this holds, given up once.
        unsafe { xpc_release(self.0) };
    }
}
