use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use fvm_common_base::protocol::Ipv4Network;
use fvm_common_os_api::network::PrimaryNetwork;
use fvm_system_protocol::service::ExceptionRoute;

/// One user's exception rules.
pub(super) struct Rules {
    pub(super) networks: Vec<Ipv4Network>,
    pub(super) targets: Vec<Ipv4Network>,
}

/// The routes to bring in line with the ones wanted.
pub(super) struct Changes {
    pub(super) remove: Vec<ExceptionRoute>,
    pub(super) add: Vec<ExceptionRoute>,
}

impl Changes {
    pub(super) fn is_empty(&self) -> bool {
        self.remove.is_empty() && self.add.is_empty()
    }
}

/// What the system is to send around the tunnels on the network the device is on.
#[derive(Default)]
pub(super) struct Wanted {
    /// The exception routes, through the network's router.
    pub(super) routes: Vec<ExceptionRoute>,
    /// The networks on the device's own network, which it reaches there without an exception
    /// route.
    pub(super) on_own_network: Vec<Ipv4Network>,
}

/// What the system is to send around the tunnels on `network`, the network the device is on: each
/// network in `around`, and while a tunnel is up, each target of the rules that apply there. A
/// network on the device's own network is reached on it, so it gets no route; a network that has
/// one already gets no second one.
pub(super) fn wanted(
    around: &[Ipv4Network],
    tunnel_up: bool,
    rules: &BTreeMap<u32, Rules>,
    network: Option<&PrimaryNetwork>,
) -> Wanted {
    let Some(network) = network else {
        return Wanted::default();
    };
    let own = own_network(network);
    let targets = if tunnel_up {
        targets(rules, network.address)
    } else {
        Vec::new()
    };
    let mut wanted = Wanted::default();
    for destination in around.iter().chain(&targets) {
        if own.contains(destination) {
            if !wanted.on_own_network.contains(destination) {
                wanted.on_own_network.push(*destination);
            }
            continue;
        }
        if wanted
            .routes
            .iter()
            .any(|route| route.destination == *destination)
        {
            continue;
        }
        wanted.routes.push(ExceptionRoute {
            destination: *destination,
            router: network.router,
            device: network.device.clone(),
        });
    }
    wanted
}

/// The targets of the rules that apply where the device has `address`: those of every user one of
/// whose networks holds it.
pub(super) fn targets(rules: &BTreeMap<u32, Rules>, address: Ipv4Addr) -> Vec<Ipv4Network> {
    rules
        .values()
        .filter(|rules| {
            rules
                .networks
                .iter()
                .any(|network| network.contains_address(address))
        })
        .flat_map(|rules| rules.targets.iter().copied())
        .collect()
}

/// The routes in `held` that are not wanted, and the wanted routes that are not in `held`.
pub(super) fn changes(held: &[ExceptionRoute], wanted: &[ExceptionRoute]) -> Changes {
    Changes {
        remove: held
            .iter()
            .filter(|route| !wanted.contains(route))
            .cloned()
            .collect(),
        add: wanted
            .iter()
            .filter(|route| !held.contains(route))
            .cloned()
            .collect(),
    }
}

/// Whether one of `routes`, or the device's own network through one of `on_own_network`, sends all
/// of `destination` around the tunnels.
pub(super) fn covers<'a>(
    routes: impl IntoIterator<Item = &'a ExceptionRoute>,
    on_own_network: &[Ipv4Network],
    destination: Ipv4Network,
) -> bool {
    routes
        .into_iter()
        .any(|route| route.destination.contains(&destination))
        || on_own_network
            .iter()
            .any(|network| network.contains(&destination))
}

/// The device's own network on `network`.
///
/// # Panics
///
/// Panics if the system gave a prefix of more than 32 bits.
pub(super) fn own_network(network: &PrimaryNetwork) -> Ipv4Network {
    Ipv4Network::holding(network.address, network.prefix_length)
        .expect("the system gives IPv4 prefixes of at most 32 bits")
}

#[cfg(test)]
mod tests;
