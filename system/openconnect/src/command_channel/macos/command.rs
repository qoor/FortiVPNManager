use std::ffi::c_int;
use std::fs::File;
use std::io::Write;
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;

pub(super) fn send_command(pipe: c_int, command: u8) {
    // SAFETY: Commands writes only while the session is live, and the session stops it before
    // openconnect_vpninfo_free closes the pipe; ManuallyDrop leaves the pipe open.
    let pipe = ManuallyDrop::new(unsafe { File::from_raw_fd(pipe) });
    let _ = (&*pipe).write(&[command]);
}
