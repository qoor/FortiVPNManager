#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use crate::service::HelperServiceFailure;

/// What the Helper link manager asks of the OS to have the Helper's service run.
pub trait HelperService {
    /// Gets the OS to run the Helper's service, or confirms that the OS has it on. Whether the
    /// Helper itself answers is known only from the connection to it.
    ///
    /// # Errors
    ///
    /// Returns why the OS does not run the service.
    fn run_service() -> Result<(), HelperServiceFailure>;
}
