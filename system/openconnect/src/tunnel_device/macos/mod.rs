mod driver;
mod opening;

use std::io;
use std::os::fd::OwnedFd;
use std::sync::OnceLock;

use super::TunnelDevice;
use crate::Session;
use crate::ffi::OpenConnectInfo;

impl TunnelDevice for Session<'_> {
    type Device = OwnedFd;

    fn prepare_tunnel_driver() -> io::Result<()> {
        driver::prepare_tunnel_driver();
        Ok(())
    }

    fn open_tunnel_device(
        vpninfo: *mut OpenConnectInfo,
        device: &OnceLock<OwnedFd>,
    ) -> Result<String, String> {
        opening::open_tunnel_device(vpninfo, device)
    }
}
