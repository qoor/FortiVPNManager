use std::io;
use std::ptr;

use widestring::U16CString;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::EventLog::{
    DeregisterEventSource, EVENTLOG_ERROR_TYPE, EVENTLOG_INFORMATION_TYPE, RegisterEventSourceW,
    ReportEventW,
};

/// The type of a line in the event log.
#[derive(Clone, Copy)]
pub enum EventType {
    Information,
    Error,
}

/// A source of the Application event log, registered while this value lives.
pub struct EventSource {
    source: HANDLE,
}

// SAFETY: an event source's handle is not bound to the thread that opened it.
unsafe impl Send for EventSource {}

impl EventSource {
    /// Registers the source named `name`, up to its first NUL, on this PC.
    ///
    /// # Errors
    ///
    /// Returns the error when the event log does not register the source.
    pub fn register(name: &str) -> io::Result<Self> {
        let name = U16CString::from_str_truncate(name);
        // SAFETY: no other PC is named, and the source's name is a wide C string that lives
        // through the call.
        let source = unsafe { RegisterEventSourceW(ptr::null(), name.as_ptr()) };
        if source.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { source })
    }

    /// Writes one line of the type `kind` with the ID `event`, up to its first NUL.
    ///
    /// # Errors
    ///
    /// Returns the error when the event log does not take the line.
    pub fn report(&self, kind: EventType, event: u32, text: &str) -> io::Result<()> {
        let kind = match kind {
            EventType::Information => EVENTLOG_INFORMATION_TYPE,
            EventType::Error => EVENTLOG_ERROR_TYPE,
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
                event,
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

impl Drop for EventSource {
    fn drop(&mut self) {
        // SAFETY: the handle is the one `RegisterEventSourceW` gave, and it is given up once.
        unsafe { DeregisterEventSource(self.source) };
    }
}

#[cfg(test)]
mod tests;
