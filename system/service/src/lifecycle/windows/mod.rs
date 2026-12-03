mod entry;
mod restart;
mod state_report;
mod stop_notice;

use std::io;

use super::{Lifecycle, ServiceState};
use crate::VpnHelperService;

impl Lifecycle for VpnHelperService {
    fn enter_service(serve: impl FnOnce() + Send + 'static) -> io::Result<()> {
        entry::enter_service(serve)
    }

    fn connect_stop_notice(stop: impl Fn() + Send + 'static) {
        stop_notice::connect_stop_notice(stop);
    }

    fn report_state(state: ServiceState) {
        state_report::report_state(state);
    }

    fn end_process_for_restart() -> ! {
        restart::end_process_for_restart()
    }
}
