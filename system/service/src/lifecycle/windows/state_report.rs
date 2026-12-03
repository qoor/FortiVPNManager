use std::sync::OnceLock;
use std::time::Duration;

use windows_service::service::{
    self, ServiceControlAccept, ServiceExitCode, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::ServiceStatusHandle;

use crate::lifecycle::ServiceState;

/// How long the service control manager is told a stop may take: as long as the installer lets
/// Windows wait for the Helper when it shuts down, and as long as Windows Installer waits for a stop.
const STOP_WAIT: Duration = Duration::from_secs(30);
/// How long the service control manager is told the Helper's preparation may take.
const START_WAIT: Duration = Duration::from_secs(30);

/// Where the service's state is reported to, which connecting the stop notice gives.
pub(super) static STATUS: OnceLock<ServiceStatusHandle> = OnceLock::new();

/// Tells the service control manager the service's state. Only the running service takes stop
/// notices, and a pending start or stop says how long it may take.
pub(super) fn report_state(state: ServiceState) {
    let (current_state, controls_accepted, wait_hint) = match state {
        ServiceState::Starting => (
            service::ServiceState::StartPending,
            ServiceControlAccept::empty(),
            START_WAIT,
        ),
        ServiceState::Running => (
            service::ServiceState::Running,
            ServiceControlAccept::STOP | ServiceControlAccept::PRESHUTDOWN,
            Duration::ZERO,
        ),
        ServiceState::Stopping => (
            service::ServiceState::StopPending,
            ServiceControlAccept::empty(),
            STOP_WAIT,
        ),
        ServiceState::Stopped => (
            service::ServiceState::Stopped,
            ServiceControlAccept::empty(),
            Duration::ZERO,
        ),
    };
    STATUS
        .get()
        .expect("the stop notice is connected before the state is reported")
        .set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state,
            controls_accepted,
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint,
            process_id: None,
        })
        .expect("the service's state can be reported");
}
