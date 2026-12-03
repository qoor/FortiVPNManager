use std::io;

use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

/// Ends this process at once with `exit_code`.
///
/// # Errors
///
/// Returns the error Windows gives when it does not end the process.
pub fn terminate_current_process(exit_code: u32) -> io::Result<()> {
    // SAFETY: the handle is the one `GetCurrentProcess` gives for this process.
    if unsafe { TerminateProcess(GetCurrentProcess(), exit_code) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
