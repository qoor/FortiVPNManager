use std::io;

#[cfg(feature = "test-support")]
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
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

/// The number of the sign-in session the process `process_id` runs in.
///
/// # Errors
///
/// Returns the error Windows gives when it does not say, as when there is no such process.
#[cfg(feature = "test-support")]
pub fn process_id_to_session_id(process_id: u32) -> io::Result<u32> {
    let mut session = 0;
    // SAFETY: `session` is a place to write to.
    if unsafe { ProcessIdToSessionId(process_id, &raw mut session) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(session)
}
