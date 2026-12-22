use std::io;
use std::mem;
use std::ptr;

use widestring::U16CString;
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Opens `target`, a file or a URL, with the program the user chose for it. COM is made ready on
/// the calling thread for the call and released after it, and the call returns once the opening
/// was handed over.
///
/// # Errors
///
/// Returns the error Windows gives when COM cannot be made ready on the thread, or when the target
/// is not opened.
///
/// # Panics
///
/// Panics if the structure Windows takes for the call is 4 GiB or larger.
pub fn shell_open(target: &str) -> io::Result<()> {
    let verb = U16CString::from_str_truncate("open");
    let file = U16CString::from_str_truncate(target);
    let mode = (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).cast_unsigned();
    // SAFETY: the reserved pointer is null, as it must be.
    let initialized = unsafe { CoInitializeEx(ptr::null(), mode) };
    if initialized < 0 {
        return Err(io::Error::from_raw_os_error(initialized));
    }
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(mem::size_of::<SHELLEXECUTEINFOW>())
            .expect("the structure is smaller than 4 GiB"),
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..SHELLEXECUTEINFOW::default()
    };
    // SAFETY: the structure and its two wide C strings live through the call.
    let opened = unsafe { ShellExecuteExW(&raw mut info) } != 0;
    let error = io::Error::last_os_error();
    // SAFETY: balances the CoInitializeEx above, which succeeded on this thread.
    unsafe { CoUninitialize() };
    if opened { Ok(()) } else { Err(error) }
}
