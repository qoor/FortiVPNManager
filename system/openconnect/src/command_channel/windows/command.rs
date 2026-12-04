use windows_sys::Win32::Networking::WinSock::send;

pub(super) fn send_command(pipe: usize, command: u8) {
    // SAFETY: Commands writes only while the session is live, and the session stops it before
    // openconnect_vpninfo_free closes the socket; the byte is live for the call.
    unsafe { send(pipe, &raw const command, 1, 0) };
}
