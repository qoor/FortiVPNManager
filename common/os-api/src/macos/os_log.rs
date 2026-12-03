use std::ffi::{CStr, c_char, c_void};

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

/// The type of a line in the unified log.
#[derive(Clone, Copy)]
pub enum OsLogType {
    Default,
    Info,
    Error,
    Fault,
}

/// A log object of the unified log: one category of one subsystem.
pub struct OsLog {
    log: *mut c_void,
}

// SAFETY: the system lets a log object be used from any thread and keeps it for the process.
unsafe impl Send for OsLog {}

impl OsLog {
    /// The log object of `category` in `subsystem`.
    #[must_use]
    pub fn create(subsystem: &CStr, category: &CStr) -> Self {
        // SAFETY: both names are C strings that live through the call.
        let log = unsafe { os_log_create(subsystem.as_ptr(), category.as_ptr()) };
        Self { log }
    }

    /// Writes one line of the type `kind`, up to its first NUL.
    pub fn write(&self, kind: OsLogType, text: &str) {
        let kind = match kind {
            OsLogType::Default => 0x00,
            OsLogType::Info => 0x01,
            OsLogType::Error => 0x10,
            OsLogType::Fault => 0x11,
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
