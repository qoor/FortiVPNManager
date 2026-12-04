use std::ffi::c_int;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::OnceLock;

use nix::sys::socket::{
    AddressFamily, SockFlag, SockProtocol, SockType, SysControlAddr, connect, socket,
};

use crate::ffi::OpenConnectInfo;

const UTUN_CONTROL_NAME: &str = "com.apple.net.utun_control";

unsafe extern "C" {
    fn openconnect_setup_tun_fd(vpninfo: *mut OpenConnectInfo, tun_fd: c_int) -> c_int;
}

fn open_utun() -> io::Result<(OwnedFd, String)> {
    let fd = socket(
        AddressFamily::System,
        SockType::Datagram,
        SockFlag::empty(),
        SockProtocol::KextControl,
    )?;
    let id = SysControlAddr::from_name(fd.as_raw_fd(), UTUN_CONTROL_NAME, 0)?.id();
    for unit in 0..255 {
        if connect(fd.as_raw_fd(), &SysControlAddr::new(id, unit + 1)).is_ok() {
            return Ok((fd, format!("utun{unit}")));
        }
    }
    Err(io::Error::last_os_error())
}

/// Opens the session's tunnel device and gives it to openconnect.
pub(super) fn open_tunnel_device(
    vpninfo: *mut OpenConnectInfo,
    device: &OnceLock<OwnedFd>,
) -> Result<String, String> {
    let (fd, name) = open_utun().map_err(|error| format!("utun cannot be opened: {error}"))?;
    let raw = fd.as_raw_fd();
    device
        .set(fd)
        .expect("openconnect sets up a session's tunnel once");
    // SAFETY: The session is live; `device` keeps the device open until after
    // openconnect_vpninfo_free, and openconnect closes a tunnel device only for a vpnc-script,
    // which the session never sets.
    if unsafe { openconnect_setup_tun_fd(vpninfo, raw) } == 0 {
        Ok(name)
    } else {
        Err(format!("openconnect did not take {name}"))
    }
}
