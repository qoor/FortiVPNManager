use std::panic;
use std::process;
use std::sync::Arc;
use std::thread;

use fvm_common_os_api::{process as os_process, service};
use fvm_system_log::{LogManager, SystemLogLevel};
use fvm_system_protocol::service::ServiceMessage;
use fvm_system_service::VpnHelperService;

fn main() {
    panic::set_hook(Box::new(|info| {
        let thread = thread::current();
        let name = thread.name().unwrap_or("<unnamed>");
        let text = format!("thread '{name}' {info}").replace('\n', " ");
        LogManager::record_system(SystemLogLevel::Fault, &text);
        os_process::end_for_restart();
    }));
    let helper = Arc::new(VpnHelperService::new());
    let stopping = Arc::clone(&helper);
    let preparing = Arc::clone(&helper);
    let served = service::run(
        move || stopping.push(ServiceMessage::StopRequested),
        move || preparing.init(),
        move || helper.run(),
    );
    if let Err(error) = served {
        eprintln!(
            "FortiVPNManagerHelper cannot run as the FortiVPNManager Helper service: {error}"
        );
        process::exit(1);
    }
}
