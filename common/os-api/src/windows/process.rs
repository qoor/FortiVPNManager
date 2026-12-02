use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

/// The exit code of an intended restart.
const RESTART_EXIT_CODE: u32 = 4;

/// Ends the Helper so that the service control manager starts it again: the process ends at once
/// with the restart's exit code, without telling the service control manager the service stopped.
/// If Windows does not end it, the process aborts.
pub fn end_for_restart() -> ! {
    // SAFETY: the handle is the one `GetCurrentProcess` gives for this process.
    unsafe { TerminateProcess(GetCurrentProcess(), RESTART_EXIT_CODE) };
    std::process::abort()
}
