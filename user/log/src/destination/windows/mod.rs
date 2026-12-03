mod folder;
mod system_log;

use std::path::PathBuf;

use fvm_common_os_api::event_log::EventSource;

use super::Destination;
use crate::{LogManager, SystemLogLevel};

impl Destination for LogManager {
    type SystemLog = Option<EventSource>;

    fn log_folder() -> PathBuf {
        folder::log_folder()
    }

    fn open_system_log() -> Option<EventSource> {
        system_log::open_system_log()
    }

    fn write_system_log(log: &Option<EventSource>, level: SystemLogLevel, text: &str) {
        system_log::write_system_log(log.as_ref(), level, text);
    }
}
