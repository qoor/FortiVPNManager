use fvm_common_base::constants::HELPER_SERVICE_NAME;
use windows_service::service::ServiceControl;
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};

use super::state_report::STATUS;

/// Calls `stop` each time the service control manager asks the Helper to stop: for a stop and
/// before Windows shuts down. The service control manager sends them only while the service is
/// reported running.
pub(super) fn connect_stop_notice(stop: impl Fn() + Send + 'static) {
    let handler = move |control| match control {
        ServiceControl::Stop | ServiceControl::Preshutdown => {
            stop();
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let handle = service_control_handler::register(HELPER_SERVICE_NAME, handler)
        .expect("the service's control handler can be registered");
    let _ = STATUS.set(handle);
}
