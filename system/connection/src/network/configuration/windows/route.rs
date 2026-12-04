use std::io;
use std::net::Ipv4Addr;

use fvm_common_os_api::ip_helper;
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_NOT_FOUND, ERROR_OBJECT_ALREADY_EXISTS,
};
use windows_sys::Win32::NetworkManagement::IpHelper::MIB_IPFORWARD_ROW2;
use windows_sys::Win32::Networking::WinSock::{
    AF_INET, IN_ADDR, IN_ADDR_0, SOCKADDR_IN, SOCKADDR_INET,
};

use crate::network::configuration::{Added, Route};

/// Adds `route`. Windows forgets the routes added here at a restart.
pub(super) fn add_route(route: &Route) -> io::Result<Added> {
    let row = forward_row(route)?;
    match ip_helper::create_ip_forward_entry(&row) {
        Ok(()) => Ok(Added::New),
        Err(error)
            if error.raw_os_error().map(i32::cast_unsigned)
                == Some(ERROR_OBJECT_ALREADY_EXISTS) =>
        {
            Ok(Added::AlreadyThere)
        }
        Err(error) => Err(error),
    }
}

/// Deletes `route`. A route that is not there, or whose device is gone, counts as deleted.
pub(super) fn delete_route(route: &Route) -> io::Result<()> {
    let Ok(row) = forward_row(route) else {
        return Ok(());
    };
    match ip_helper::delete_ip_forward_entry(&row) {
        Err(error)
            if matches!(
                error.raw_os_error().map(i32::cast_unsigned),
                Some(ERROR_NOT_FOUND | ERROR_FILE_NOT_FOUND)
            ) =>
        {
            Ok(())
        }
        deleted => deleted,
    }
}

/// Makes the route to the destination of `from` go where `to` goes: the new route is added before
/// the old one is deleted, so that the destination is never without one.
pub(super) fn move_route(from: &Route, to: &Route) -> io::Result<()> {
    add_route(to)?;
    delete_route(from)
}

fn forward_row(route: &Route) -> io::Result<MIB_IPFORWARD_ROW2> {
    let mut row = ip_helper::initialize_ip_forward_entry();
    row.InterfaceLuid = ip_helper::interface_luid(&route.device)?;
    row.DestinationPrefix.Prefix = sockaddr(route.destination);
    row.DestinationPrefix.PrefixLength = route.prefix_length;
    row.NextHop = sockaddr(route.router.unwrap_or(Ipv4Addr::UNSPECIFIED));
    row.Metric = 0;
    Ok(row)
}

/// `address` as the calls take it: no port, and zeros past the address.
pub(super) fn sockaddr(address: Ipv4Addr) -> SOCKADDR_INET {
    let mut raw = SOCKADDR_INET::default();
    raw.Ipv4 = SOCKADDR_IN {
        sin_family: AF_INET,
        sin_addr: IN_ADDR {
            S_un: IN_ADDR_0 {
                S_addr: u32::from_ne_bytes(address.octets()),
            },
        },
        ..Default::default()
    };
    raw
}

#[cfg(test)]
mod tests;
