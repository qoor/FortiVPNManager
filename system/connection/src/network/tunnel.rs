use fvm_common_base::protocol::Ipv4Network;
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

#[cfg(test)]
mod tests;
