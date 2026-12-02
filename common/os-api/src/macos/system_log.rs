use std::ffi::{CStr, c_char, c_void};

const SUBSYSTEM: &CStr = c"com.qoor.FortiVPNManager";
const HELPER: &CStr = c"helper";
const APP: &CStr = c"app";

// SAFETY: the declarations are those of <os/log.h>, with the log object as an untyped pointer, and
// `__dso_handle` is the symbol the linker gives every program for its own image.
unsafe extern "C" {
    static __dso_handle: c_void;

    fn os_log_create(subsystem: *const c_char, category: *const c_char) -> *mut c_void;
    fn _os_log_impl(
        dso: *const c_void,
        log: *mut c_void,
        kind: u8,
        format: *const c_char,
        buffer: *const u8,
        size: u32,
    );
}

/// The format of every line: one string that is shown as it is. The OS log takes a format from
/// this section of the program only.
#[unsafe(link_section = "__TEXT,__oslogstring,cstring_literals")]
static FORMAT: [u8; 11] = *b"%{public}s\0";

/// How serious a line in the OS log is.
#[derive(Clone, Copy)]
pub enum Level {
    Info,
    Notice,
    Error,
    Fault,
}

/// The OS log of one part of this product: the unified log.
pub struct SystemLog {
    log: *mut c_void,
}

// SAFETY: the system lets a log object be used from any thread and keeps it for the process.
unsafe impl Send for SystemLog {}

impl SystemLog {
    /// Opens the Helper's part of the OS log.
    #[must_use]
    pub fn helper() -> Self {
        // SAFETY: both names are C strings that live through the call.
        let log = unsafe { os_log_create(SUBSYSTEM.as_ptr(), HELPER.as_ptr()) };
        Self { log }
    }

    /// Opens the app's part of the OS log.
    #[must_use]
    pub fn app() -> Self {
        // SAFETY: both names are C strings that live through the call.
        let log = unsafe { os_log_create(SUBSYSTEM.as_ptr(), APP.as_ptr()) };
        Self { log }
    }

    /// Writes one line, up to its first NUL.
    pub fn write(&self, level: Level, text: &str) {
        let kind = match level {
            Level::Info => 0x01,
            Level::Notice => 0x00,
            Level::Error => 0x10,
            Level::Fault => 0x11,
        };
        let end = text.find('\0').unwrap_or(text.len());
        let mut text = text.as_bytes()[..end].to_vec();
        text.push(0);
        let mut buffer = [0; 12];
        buffer[0] = 0x02;
        buffer[1] = 1;
        buffer[2] = 0x22;
        buffer[3] = 8;
        buffer[4..].copy_from_slice(&(text.as_ptr() as usize).to_ne_bytes());
        // SAFETY: the call is the one `os_log_with_type(log, kind, "%{public}s", text)` compiles
        // to. The log came from `os_log_create`, the format is in the section the OS log reads it
        // from, and the buffer has the layout the compiler builds for that format: a summary byte
        // (an item that is not a number), the count of items (one), then the item's kind and
        // visibility (a C string, public), its size (a pointer's) and the pointer itself, to bytes
        // that end with a NUL and live through the call.
        unsafe {
            _os_log_impl(
                &raw const __dso_handle,
                self.log,
                kind,
                FORMAT.as_ptr().cast(),
                buffer.as_ptr(),
                12,
            );
        }
    }
}
