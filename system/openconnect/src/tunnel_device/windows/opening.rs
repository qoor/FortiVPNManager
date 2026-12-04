use std::ffi::{c_char, c_int};
use std::ptr;

use crate::ffi::OpenConnectInfo;
use crate::text;

#[link(name = "libopenconnect-5", kind = "raw-dylib")]
unsafe extern "C" {
    fn openconnect_setup_tun_device(
        vpninfo: *mut OpenConnectInfo,
        vpnc_script: *const c_char,
        ifname: *const c_char,
    ) -> c_int;
    fn openconnect_get_ifname(vpninfo: *mut OpenConnectInfo) -> *const c_char;
}

/// Has openconnect open the session's tunnel device.
pub(super) fn open_tunnel_device(vpninfo: *mut OpenConnectInfo) -> Result<String, String> {
    // SAFETY: The session is live; without a script or a name openconnect picks its own.
    if unsafe { openconnect_setup_tun_device(vpninfo, ptr::null(), ptr::null()) } != 0 {
        return Err("openconnect cannot set up the tunnel device".to_owned());
    }
    // SAFETY: The session is live; the name is null or NUL-terminated.
    unsafe { text(openconnect_get_ifname(vpninfo)) }
        .ok_or_else(|| "openconnect gave the tunnel device no name".to_owned())
}
