use std::io;

use fvm_common_os_api::ip_helper;
use widestring::U16CStr;
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Networking::WinSock::IpDadStatePreferred;

use crate::network::configuration::PrimaryNetwork;

/// The network the device is on; none when it is on no IPv4 network with a router. Of the default
/// routes through a router on a device that is up and has a usable address, the one with the
/// lowest metric is the network's.
pub(super) fn primary_network() -> io::Result<Option<PrimaryNetwork>> {
    let addresses = ip_helper::ipv4_unicast_address_table()?;
    let mut lowest: Option<(u32, PrimaryNetwork)> = None;
    for route in ip_helper::ipv4_forward_table()? {
        let router = ip_helper::ipv4(&route.NextHop);
        if route.DestinationPrefix.PrefixLength != 0 || router.is_unspecified() {
            continue;
        }
        let Ok(device) = ip_helper::interface_entry(route.InterfaceLuid) else {
            continue;
        };
        let alias = U16CStr::from_slice_truncate(&device.Alias)
            .map_or_else(|_| String::new(), U16CStr::to_string_lossy);
        if device.OperStatus != IfOperStatusUp {
            continue;
        }
        let Some(address) = addresses.iter().find(|address| {
            ip_helper::luid_value(address.InterfaceLuid)
                == ip_helper::luid_value(route.InterfaceLuid)
                && address.DadState == IpDadStatePreferred
        }) else {
            continue;
        };
        let Ok(settings) = ip_helper::ipv4_interface_entry(route.InterfaceLuid) else {
            continue;
        };
        let metric = route.Metric.saturating_add(settings.Metric);
        if lowest.as_ref().is_none_or(|(lowest, _)| metric < *lowest) {
            let network = PrimaryNetwork {
                device: alias.clone(),
                name: alias,
                address: ip_helper::ipv4(&address.Address),
                prefix_length: address.OnLinkPrefixLength,
                router,
            };
            lowest = Some((metric, network));
        }
    }
    Ok(lowest.map(|(_, network)| network))
}
