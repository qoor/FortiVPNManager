mod driver;
mod opening;

use std::io;
use std::sync::OnceLock;

use super::TunnelDevice;
use crate::Session;
use crate::ffi::OpenConnectInfo;

impl TunnelDevice for Session<'_> {
    type Device = ();

    fn prepare_tunnel_driver() -> io::Result<()> {
        driver::prepare_tunnel_driver()
    }

    fn open_tunnel_device(
        vpninfo: *mut OpenConnectInfo,
        _: &OnceLock<()>,
    ) -> Result<String, String> {
        opening::open_tunnel_device(vpninfo)
    }
}
