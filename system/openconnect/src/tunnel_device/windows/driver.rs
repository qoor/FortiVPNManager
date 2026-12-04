use std::io;
use std::ptr;

use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LoadLibraryExW,
};

pub(super) fn prepare_tunnel_driver() -> io::Result<()> {
    let name = widestring::U16CString::from_str("wintun.dll").expect("the name has no NUL");
    // SAFETY: The name is NUL-terminated and live for the call, which only reads it; the reserved
    // file handle is null.
    let module = unsafe {
        LoadLibraryExW(
            name.as_ptr(),
            ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_APPLICATION_DIR,
        )
    };
    if module.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
