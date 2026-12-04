#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::io;
use std::sync::OnceLock;

use crate::ffi::OpenConnectInfo;

/// What a session asks of the OS to give openconnect a tunnel device: the driver the devices need,
/// and the session's own device.
pub trait TunnelDevice {
    /// What a session keeps of its tunnel device until it is freed.
    type Device;

    /// Makes the driver of the tunnel devices ready, once for the process.
    ///
    /// # Errors
    ///
    /// Returns the error when the driver cannot be made ready.
    fn prepare_tunnel_driver() -> io::Result<()>;

    /// Opens the tunnel device of the session `vpninfo`, inside its `setup_tun` callback, and has
    /// openconnect use it. What has to stay open until the session is freed goes into `device`.
    /// Returns the name the OS gives the device.
    ///
    /// # Errors
    ///
    /// Returns why the device could not be opened, or openconnect did not take it.
    fn open_tunnel_device(
        vpninfo: *mut OpenConnectInfo,
        device: &OnceLock<Self::Device>,
    ) -> Result<String, String>;
}
