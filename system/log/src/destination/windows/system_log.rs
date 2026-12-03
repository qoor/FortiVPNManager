use fvm_common_os_api::event_log::{EventSource, EventType};

use crate::SystemLogLevel;

const SOURCE: &str = "FortiVPNManager Helper";
/// The ID every line has in the event log.
const EVENT: u32 = 1;

/// Opens the Helper's source of the Application event log; none when the event log does not
/// register it, and then the lines for the OS log are dropped.
pub(super) fn open_system_log() -> Option<EventSource> {
    EventSource::register(SOURCE).ok()
}

/// Writes one line to the event log, up to its first NUL. A line the event log does not take is
/// dropped.
pub(super) fn write_system_log(log: Option<&EventSource>, level: SystemLogLevel, text: &str) {
    let kind = match level {
        SystemLogLevel::Info | SystemLogLevel::Notice => EventType::Information,
        SystemLogLevel::Error | SystemLogLevel::Fault => EventType::Error,
    };
    if let Some(log) = log {
        let _ = log.report(kind, EVENT, text);
    }
}
