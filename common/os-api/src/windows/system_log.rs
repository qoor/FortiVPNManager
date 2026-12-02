use std::io;
use std::ptr;

use widestring::{U16CStr, U16CString, u16cstr};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::EventLog::{
    DeregisterEventSource, EVENTLOG_ERROR_TYPE, EVENTLOG_INFORMATION_TYPE, RegisterEventSourceW,
    ReportEventW,
};

const HELPER: &U16CStr = u16cstr!("FortiVPNManager Helper");
const APP: &U16CStr = u16cstr!("FortiVPNManager");
/// The ID every line has in the event log.
const EVENT: u32 = 1;

/// How serious a line in the OS log is.
#[derive(Clone, Copy)]
pub enum Level {
    Info,
    Notice,
    Error,
    Fault,
}

/// The OS log of one part of this product: a source of the Application event log.
pub struct SystemLog {
    source: HANDLE,
}

// SAFETY: an event source's handle is not bound to the thread that opened it.
unsafe impl Send for SystemLog {}

impl SystemLog {
    /// Opens the Helper's part of the OS log.
    #[must_use]
    pub fn helper() -> Self {
        Self::open(HELPER)
    }

    /// Opens the app's part of the OS log.
    #[must_use]
    pub fn app() -> Self {
        Self::open(APP)
    }

    fn open(source: &U16CStr) -> Self {
        // SAFETY: no other PC is named, and the source's name is a wide C string that lives
        // through the call.
        let source = unsafe { RegisterEventSourceW(ptr::null(), source.as_ptr()) };
        Self { source }
    }

    /// Writes one line, up to its first NUL.
    pub fn write(&self, level: Level, text: &str) {
        let _ = self.report(level, text);
    }

    fn report(&self, level: Level, text: &str) -> io::Result<()> {
        let kind = match level {
            Level::Info | Level::Notice => EVENTLOG_INFORMATION_TYPE,
            Level::Error | Level::Fault => EVENTLOG_ERROR_TYPE,
        };
        let text = U16CString::from_str_truncate(text);
        let strings = [text.as_ptr()];
        // SAFETY: the handle is the one `RegisterEventSourceW` gave, no user and no data are given,
        // and the one string is a wide C string that lives through the call.
        let reported = unsafe {
            ReportEventW(
                self.source,
                kind,
                0,
                EVENT,
                ptr::null_mut(),
                1,
                0,
                strings.as_ptr(),
                ptr::null(),
            )
        };
        if reported == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for SystemLog {
    fn drop(&mut self) {
        // SAFETY: the handle is the one `RegisterEventSourceW` gave, and it is given up once.
        unsafe { DeregisterEventSource(self.source) };
    }
}

#[cfg(test)]
mod tests;
