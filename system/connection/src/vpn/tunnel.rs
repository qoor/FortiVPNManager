use std::net::Ipv4Addr;

use fvm_common_base::protocol::{Ipv4Network, SessionId, TunnelProblem};
use fvm_system_openconnect::IpInfo;
use fvm_system_protocol::service::TunnelSetup;

/// The smallest MTU an IPv4 link has (RFC 791).
const MIN_MTU: i32 = 68;
/// The largest IPv4 packet, by its total length field.
const MAX_MTU: i32 = 65_535;

/// The tunnel settings the gateway gave a session, as the network manager takes them. The IPv6 and
/// WINS values are left out. The settings cannot be used when a value cannot be read, the tunnel
/// would take all traffic or what goes to the gateway, or the gateway excluded IPv4 networks from
/// the tunnel.
pub(super) fn setup(
    session: SessionId,
    device: String,
    settings: &IpInfo,
) -> Result<TunnelSetup, TunnelProblem> {
    let gateway = address(settings.gateway.as_deref()).ok_or(TunnelProblem::Gateway)?;
    let own = address(settings.address.as_deref()).ok_or(TunnelProblem::Address)?;
    let prefix_length = match text(settings.netmask.as_deref()) {
        None => 32,
        Some(netmask) => mask_length(netmask).ok_or(TunnelProblem::Netmask)?,
    };
    if !(MIN_MTU..=MAX_MTU).contains(&settings.mtu) {
        return Err(TunnelProblem::Mtu);
    }
    let mtu = u32::try_from(settings.mtu).expect("the MTU is in range");
    let routes = networks(&settings.split_includes)?;
    if routes.is_empty() || routes.iter().any(|route| route.prefix_length() == 0) {
        return Err(TunnelProblem::FullTunnel);
    }
    if settings
        .split_excludes
        .iter()
        .any(|network| !network.contains(':'))
    {
        return Err(TunnelProblem::ExcludedNetworks);
    }
    if routes.iter().any(|route| route.contains_address(gateway)) {
        return Err(TunnelProblem::GatewayInTunnel);
    }
    Ok(TunnelSetup {
        session,
        device,
        address: own,
        prefix_length,
        mtu,
        routes,
    })
}

/// The IPv4 networks among `written`, each as `address`, `address/length` or `address/netmask`.
/// An IPv6 network is left out.
fn networks(written: &[String]) -> Result<Vec<Ipv4Network>, TunnelProblem> {
    let mut networks = Vec::new();
    for network in written {
        if network.contains(':') {
            continue;
        }
        let (address, length) = match network.split_once('/') {
            None => (network.as_str(), Some(32)),
            Some((address, mask)) => (
                address,
                mask.parse::<u8>().ok().or_else(|| mask_length(mask)),
            ),
        };
        let network = address
            .parse()
            .ok()
            .zip(length)
            .and_then(|(address, length)| Ipv4Network::holding(address, length))
            .ok_or(TunnelProblem::Network)?;
        if !networks.contains(&network) {
            networks.push(network);
        }
    }
    Ok(networks)
}

/// The length of a netmask whose bits are all set before all clear ones.
fn mask_length(netmask: &str) -> Option<u8> {
    let bits = u32::from(netmask.parse::<Ipv4Addr>().ok()?);
    let length = bits.leading_ones();
    (bits.checked_shl(length).unwrap_or(0) == 0)
        .then(|| u8::try_from(length).expect("a netmask has at most 32 bits"))
}

fn address(written: Option<&str>) -> Option<Ipv4Addr> {
    text(written)?.parse().ok()
}

fn text(written: Option<&str>) -> Option<&str> {
    written.filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests;
