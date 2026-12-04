use std::io;
use std::net::Ipv4Addr;

use fvm_common_os_api::ip_helper;
use windows_sys::Win32::Networking::WinSock::IpDadStatePreferred;

use super::route::sockaddr;

/// Gives the tunnel device `device` its address alone and its MTU.
pub(super) fn set_tunnel_address(device: &str, address: Ipv4Addr, mtu: u32) -> io::Result<()> {
    let luid = ip_helper::interface_luid(device)?;
    let mut row = ip_helper::initialize_unicast_ip_address_entry();
    row.InterfaceLuid = luid;
    row.Address = sockaddr(address);
    row.OnLinkPrefixLength = 32;
    row.DadState = IpDadStatePreferred;
    ip_helper::create_unicast_ip_address_entry(&row)?;
    let mut settings = ip_helper::ipv4_interface_entry(luid)?;
    settings.NlMtu = mtu;
    settings.SitePrefixLength = 0;
    ip_helper::set_ip_interface_entry(&mut settings)
}
