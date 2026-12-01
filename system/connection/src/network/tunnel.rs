use fvm_common_base::protocol::Ipv4Network;
use fvm_common_os_api::network::Dns;
use fvm_system_protocol::service::TunnelSetup;

/// The networks the tunnel carries: its own network, when it holds more than its address, and the
/// ones the gateway gave.
pub(super) fn routes(setup: &TunnelSetup) -> Vec<Ipv4Network> {
    let mut routes: Vec<Ipv4Network> = Ipv4Network::holding(setup.address, setup.prefix_length)
        .filter(|own| own.prefix_length() < 32)
        .into_iter()
        .collect();
    for network in &setup.routes {
        if !routes.contains(network) {
            routes.push(*network);
        }
    }
    routes
}

/// The networks that go around the tunnel: the ones the gateway excluded, and the VPN server when
/// the tunnel would take what goes to it.
pub(super) fn around(setup: &TunnelSetup) -> Vec<Ipv4Network> {
    let mut around = setup.excluded.clone();
    let server = Ipv4Network::host(setup.server);
    let taken = setup.routes.iter().any(|network| network.contains(&server));
    if taken && !around.iter().any(|network| network.contains(&server)) {
        around.push(server);
    }
    around
}

/// The tunnel's DNS settings, when the gateway gave servers. The domains the gateway gave are the
/// ones the servers answer.
pub(super) fn dns(setup: &TunnelSetup) -> Option<Dns> {
    if setup.dns.servers.is_empty() {
        return None;
    }
    let mut match_domains = setup.dns.domains.clone();
    for domain in &setup.dns.split_domains {
        if !match_domains.contains(domain) {
            match_domains.push(domain.clone());
        }
    }
    Some(Dns {
        servers: setup.dns.servers.clone(),
        search_domains: setup.dns.domains.clone(),
        match_domains,
    })
}

#[cfg(test)]
mod tests;
