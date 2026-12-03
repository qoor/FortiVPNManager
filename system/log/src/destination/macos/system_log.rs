use std::ffi::CStr;

use fvm_common_os_api::os_log::{OsLog, OsLogType};

use crate::SystemLogLevel;

const SUBSYSTEM: &CStr = c"com.qoor.FortiVPNManager";
const CATEGORY: &CStr = c"helper";

/// Opens the Helper's part of the unified log.
pub(super) fn open_system_log() -> OsLog {
    OsLog::create(SUBSYSTEM, CATEGORY)
}

/// Writes one line to the unified log, up to its first NUL.
pub(super) fn write_system_log(log: &OsLog, level: SystemLogLevel, text: &str) {
    let kind = match level {
        SystemLogLevel::Info => OsLogType::Info,
        SystemLogLevel::Notice => OsLogType::Default,
        SystemLogLevel::Error => OsLogType::Error,
        SystemLogLevel::Fault => OsLogType::Fault,
    };
    log.write(kind, text);
}
