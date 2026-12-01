use std::net::Ipv4Addr;

use fvm_common_base::protocol::{Ipv4Network, SessionId, TunnelProblem};
use fvm_system_openconnect::IpInfo;
use fvm_system_protocol::service::{TunnelDns, TunnelSetup};

/// The smallest MTU an IPv4 link has (RFC 791).
const MIN_MTU: i32 = 68;
/// The largest IPv4 packet, by its total length field.
const MAX_MTU: i32 = 65_535;

/// The tunnel settings the gateway gave a session, as the network manager takes them, with a line
/// for each value that is left out: the IPv6 and WINS values. The settings cannot be used when a
/// value cannot be read or the tunnel would take all traffic.
pub(super) fn setup(
    session: SessionId,
    device: String,
    settings: &IpInfo,
) -> (Result<TunnelSetup, TunnelProblem>, Vec<String>) {
    let mut left_out = Vec::new();
    if let Some(address) = text(settings.address6.as_deref()) {
        left_out.push(format!("the IPv6 address {address} is not applied"));
    }
    if let Some(netmask) = text(settings.netmask6.as_deref()) {
        left_out.push(format!("the IPv6 network {netmask} is not applied"));
    }
    for server in settings.nbns.iter().filter(|server| !server.is_empty()) {
        left_out.push(format!("the WINS server {server} is not applied"));
    }
    let setup = read(session, device, settings, &mut left_out);
    (setup, left_out)
}

fn read(
    session: SessionId,
    device: String,
    settings: &IpInfo,
    left_out: &mut Vec<String>,
) -> Result<TunnelSetup, TunnelProblem> {
    let server = address(settings.gateway.as_deref()).ok_or(TunnelProblem::Gateway)?;
    let own = address(settings.address.as_deref()).ok_or(TunnelProblem::Address)?;
    let prefix_length = match text(settings.netmask.as_deref()) {
        None => 32,
        Some(netmask) => mask_length(netmask).ok_or(TunnelProblem::Netmask)?,
    };
    if !(MIN_MTU..=MAX_MTU).contains(&settings.mtu) {
        return Err(TunnelProblem::Mtu);
    }
    let mtu = u32::try_from(settings.mtu).expect("the MTU is in range");
    let routes = networks(&settings.split_includes, left_out)?;
    if routes.is_empty() || routes.iter().any(|route| route.prefix_length() == 0) {
        return Err(TunnelProblem::FullTunnel);
    }
    let excluded = networks(&settings.split_excludes, left_out)?;
    let mut servers = Vec::new();
    for server in settings
        .dns
        .iter()
        .flat_map(|servers| servers.split_whitespace())
    {
        if server.contains(':') {
            left_out.push(format!("the IPv6 DNS server {server} is not applied"));
        } else {
            servers.push(server.parse().map_err(|_| TunnelProblem::DnsServer)?);
        }
    }
    let domains = settings
        .domain
        .iter()
        .flat_map(|domains| domains.split_whitespace())
        .map(str::to_owned)
        .collect();
    Ok(TunnelSetup {
        session,
        device,
        server,
        address: own,
        prefix_length,
        mtu,
        routes,
        excluded,
        dns: TunnelDns {
            servers,
            domains,
            split_domains: settings.split_dns.clone(),
        },
    })
}

/// The IPv4 networks among `written`, each as `address`, `address/length` or `address/netmask`.
/// An IPv6 network is left out.
fn networks(
    written: &[String],
    left_out: &mut Vec<String>,
) -> Result<Vec<Ipv4Network>, TunnelProblem> {
    let mut networks = Vec::new();
    for network in written {
        if network.contains(':') {
            left_out.push(format!("the IPv6 network {network} is not applied"));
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
