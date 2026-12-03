use std::panic;
use std::thread;

use fvm_system_log::{LogManager, SystemLogLevel};
use fvm_system_service::VpnHelperService;

fn main() {
    panic::set_hook(Box::new(|info| {
        let thread = thread::current();
        let name = thread.name().unwrap_or("<unnamed>");
        let text = format!("thread '{name}' {info}").replace('\n', " ");
        LogManager::record_system(SystemLogLevel::Fault, &text);
        VpnHelperService::restart_service();
    }));
    VpnHelperService::new().run_service();
}
