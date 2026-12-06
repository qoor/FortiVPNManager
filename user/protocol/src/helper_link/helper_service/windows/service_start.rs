use std::io;

use fvm_common_base::constants::HELPER_SERVICE_NAME;
use fvm_common_base::protocol::LogLevel;
use fvm_common_os_api::services::ServiceManager;
use fvm_user_log::LogManager;
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_DISABLED,
    ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_MARKED_FOR_DELETE, ERROR_SERVICE_REQUEST_TIMEOUT,
};
use windows_sys::Win32::System::Services::{
    SC_MANAGER_CONNECT, SERVICE_NOTIFY_RUNNING, SERVICE_NOTIFY_STOPPED, SERVICE_QUERY_STATUS,
    SERVICE_RUNNING, SERVICE_START, SERVICE_START_PENDING, SERVICE_STATUS_CURRENT_STATE,
    SERVICE_STOP_PENDING, SERVICE_STOPPED,
};

use crate::service::HelperServiceFailure;

/// What is done next to have the Helper's service run.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
enum Step {
    /// The service runs.
    Done,
    /// Ask the service to start.
    Start,
    /// Ask the service to start again: the last start was not taken in time.
    StartAgain,
    /// Wait until the service runs or stops.
    Wait,
    Fail(HelperServiceFailure),
}

/// Starts the Helper's service when it does not run, and returns once it runs.
pub(super) fn run_service() -> Result<(), HelperServiceFailure> {
    let service = ServiceManager::open(SC_MANAGER_CONNECT)
        .and_then(|manager| {
            manager.open_service(HELPER_SERVICE_NAME, SERVICE_QUERY_STATUS | SERVICE_START)
        })
        .map_err(|error| failure(&error))?;
    let mut start_asked = false;
    let mut step = match service.query_service_status() {
        Ok(status) => after_status(status.dwCurrentState, start_asked),
        Err(error) => Step::Fail(failure(&error)),
    };
    loop {
        step = match step {
            Step::Done => return Ok(()),
            Step::Fail(failure) => return Err(failure),
            Step::Start => {
                start_asked = true;
                after_start(&service.start_service())
            }
            Step::StartAgain => {
                LogManager::record_app(
                    None,
                    LogLevel::Info,
                    "the Helper service did not start in time (error 1053); asking it to start again",
                );
                after_start(&service.start_service())
            }
            Step::Wait => {
                match service
                    .notify_service_status_change(SERVICE_NOTIFY_RUNNING | SERVICE_NOTIFY_STOPPED)
                {
                    Ok(status) => after_status(status.dwCurrentState, start_asked),
                    Err(error) => Step::Fail(failure(&error)),
                }
            }
        };
    }
}

/// What follows the service's state `state`. A service that stopped after it was asked to start
/// failed to start.
///
/// # Panics
///
/// Panics if the service is paused or on its way to or from a pause, which the Helper, taking no
/// pause, never is.
fn after_status(state: SERVICE_STATUS_CURRENT_STATE, start_asked: bool) -> Step {
    match state {
        SERVICE_RUNNING => Step::Done,
        SERVICE_STOPPED if start_asked => Step::Fail(HelperServiceFailure::StoppedWhileStarting),
        SERVICE_STOPPED => Step::Start,
        SERVICE_START_PENDING | SERVICE_STOP_PENDING => Step::Wait,
        state => panic!("the Helper's service takes no pause, but its state is {state}"),
    }
}

/// What follows the answer to a start.
fn after_start(started: &io::Result<()>) -> Step {
    let Err(error) = started else {
        return Step::Wait;
    };
    match error
        .raw_os_error()
        .expect("an error of the service calls has its OS code")
        .cast_unsigned()
    {
        ERROR_SERVICE_ALREADY_RUNNING => Step::Wait,
        ERROR_SERVICE_REQUEST_TIMEOUT => Step::StartAgain,
        _ => Step::Fail(failure(error)),
    }
}

/// Why the service cannot be made to run, by the error Windows gave.
fn failure(error: &io::Error) -> HelperServiceFailure {
    match error
        .raw_os_error()
        .expect("an error of the service calls has its OS code")
        .cast_unsigned()
    {
        ERROR_SERVICE_DOES_NOT_EXIST | ERROR_SERVICE_MARKED_FOR_DELETE => {
            HelperServiceFailure::NotInstalled
        }
        ERROR_SERVICE_DISABLED => HelperServiceFailure::Disabled,
        ERROR_ACCESS_DENIED => HelperServiceFailure::NoPermission,
        code => HelperServiceFailure::Os(code.cast_signed()),
    }
}

#[cfg(test)]
mod tests;
