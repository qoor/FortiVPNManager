mod folder;
mod system_log;

use std::path::PathBuf;

use fvm_common_os_api::os_log::OsLog;

use super::Destination;
use crate::{LogManager, SystemLogLevel};

impl Destination for LogManager {
    type SystemLog = OsLog;

    fn log_folder() -> PathBuf {
        folder::log_folder()
    }

    fn open_system_log() -> OsLog {
        system_log::open_system_log()
    }

    fn write_system_log(log: &OsLog, level: SystemLogLevel, text: &str) {
        system_log::write_system_log(log, level, text);
    }
}
