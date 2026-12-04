use std::io;
use std::net::Ipv4Addr;

use super::route::run;

const IFCONFIG: &str = "/sbin/ifconfig";

/// Gives the tunnel device `device` its address alone and its MTU, and brings it up.
pub(super) fn set_tunnel_address(device: &str, address: Ipv4Addr, mtu: u32) -> io::Result<()> {
    let shown = address.to_string();
    let mtu = mtu.to_string();
    run(
        IFCONFIG,
        &[
            device,
            "inet",
            &shown,
            &shown,
            "netmask",
            "255.255.255.255",
            "mtu",
            &mtu,
            "up",
        ],
    )?;
    Ok(())
}
