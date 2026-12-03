#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::io;

/// A state of the Helper's service that the OS is told.
#[derive(Clone, Copy)]
pub enum ServiceState {
    Starting,
    Running,
    Stopping,
    Stopped,
}

/// What the main service asks of the OS to run as the Helper's service and to end for a restart.
pub trait Lifecycle {
    /// Runs `serve` as the Helper's service.
    ///
    /// # Errors
    ///
    /// Returns the error when the Helper cannot run as the service, and then `serve` does not run.
    fn enter_service(serve: impl FnOnce() + Send + 'static) -> io::Result<()>;

    /// Calls `stop` each time the OS asks the Helper to stop, from now on.
    ///
    /// # Panics
    ///
    /// Panics if the OS does not take the notice.
    fn connect_stop_notice(stop: impl Fn() + Send + 'static);

    /// Tells the OS the service's state.
    ///
    /// # Panics
    ///
    /// Panics if the stop notice is not connected yet or the OS does not take the state.
    fn report_state(state: ServiceState);

    /// Ends the Helper at once so that the OS starts it again.
    fn end_process_for_restart() -> !;
}
