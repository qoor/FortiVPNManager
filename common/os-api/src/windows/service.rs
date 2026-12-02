use std::io;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{
    self, ServiceControlHandlerResult, ServiceStatusHandle,
};
use windows_service::service_dispatcher;

/// The service's name, which the installer registers.
const NAME: &str = "FortiVPNManagerHelper";
/// How long the service control manager is told a stop may take: as long as the installer lets
/// Windows wait for the Helper when it shuts down, and as long as Windows Installer waits for a stop.
const STOP_WAIT: Duration = Duration::from_secs(30);
/// How long the service control manager is told the Helper's preparation may take.
const START_WAIT: Duration = Duration::from_secs(30);

type Stop = Box<dyn Fn() + Send>;
type Step = Box<dyn FnOnce() + Send>;

/// What `run` hands to the service's start, which the service control manager calls with no way to
/// pass them.
static PARTS: Mutex<Option<(Stop, Step, Step)>> = Mutex::new(None);

/// Runs `prepare` and then `serve` as the Helper's service and calls `stop` each time the service
/// control manager asks the Helper to stop: for a stop and before Windows shuts down. The service is reported starting while `prepare` runs, running once it returns, and
/// stopped once `serve` returns. Only the running service takes stop notices.
///
/// # Errors
///
/// Returns the error when the service control manager did not start the process.
///
/// # Panics
///
/// Panics if the service's control handler cannot be registered or its state cannot be reported.
pub fn run(
    stop: impl Fn() + Send + 'static,
    prepare: impl FnOnce() + Send + 'static,
    serve: impl FnOnce() + Send + 'static,
) -> io::Result<()> {
    *parts() = Some((Box::new(stop), Box::new(prepare), Box::new(serve)));
    service_dispatcher::start(NAME, service_main).map_err(|error| match error {
        windows_service::Error::Winapi(error) => error,
        error => io::Error::other(error),
    })
}

/// The service's start. Its arguments are the ones a service start may add, which the Helper does
/// not use.
extern "system" fn service_main(_argument_count: u32, _arguments: *mut *mut u16) {
    let (stop, prepare, serve) = parts()
        .take()
        .expect("the parts are handed over before the service starts");
    let status = Arc::new(OnceLock::<ServiceStatusHandle>::new());
    let handler_status = Arc::clone(&status);
    let handler = move |control| match control {
        ServiceControl::Stop | ServiceControl::Preshutdown => {
            report(
                *handler_status
                    .get()
                    .expect("a stop is accepted only after the service is reported running"),
                ServiceState::StopPending,
            );
            stop();
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let handle = service_control_handler::register(NAME, handler)
        .expect("the service's control handler can be registered");
    let _ = status.set(handle);
    report(handle, ServiceState::StartPending);
    prepare();
    report(handle, ServiceState::Running);
    serve();
    report(handle, ServiceState::Stopped);
}

/// Tells the service control manager the service's state. Only the running service takes stop
/// notices, and a pending start or stop says how long it may take.
fn report(handle: ServiceStatusHandle, state: ServiceState) {
    let (controls_accepted, wait_hint) = match state {
        ServiceState::Running => (
            ServiceControlAccept::STOP | ServiceControlAccept::PRESHUTDOWN,
            Duration::ZERO,
        ),
        ServiceState::StartPending => (ServiceControlAccept::empty(), START_WAIT),
        ServiceState::StopPending => (ServiceControlAccept::empty(), STOP_WAIT),
        _ => (ServiceControlAccept::empty(), Duration::ZERO),
    };
    handle
        .set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted,
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint,
            process_id: None,
        })
        .expect("the service's state can be reported");
}

fn parts() -> MutexGuard<'static, Option<(Stop, Step, Step)>> {
    PARTS.lock().expect("no thread panicked with it")
}
