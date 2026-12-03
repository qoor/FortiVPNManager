use fvm_common_os_api::process;

/// The exit code of an intended restart.
const RESTART_EXIT_CODE: u32 = 4;

/// Ends the Helper so that the service control manager starts it again: the process ends at once
/// with the restart's exit code, without telling the service control manager the service stopped.
/// If Windows does not end it, the process aborts.
pub(super) fn end_process_for_restart() -> ! {
    let _ = process::terminate_current_process(RESTART_EXIT_CODE);
    std::process::abort()
}
