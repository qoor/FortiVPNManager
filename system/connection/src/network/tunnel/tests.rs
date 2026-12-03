use std::net::Ipv4Addr;

use fvm_common_base::protocol::SessionId;

use super::*;

fn network(text: &str) -> Ipv4Network {
    let (address, prefix_length) = text.split_once('/').unwrap_or((text, "32"));
    Ipv4Network::new(address.parse().unwrap(), prefix_length.parse().unwrap()).unwrap()
}

fn networks(texts: &[&str]) -> Vec<Ipv4Network> {
    texts.iter().map(|text| network(text)).collect()
}

/// Settings like the ones the company's gateway gives: its networks.
fn setup(routes: &[&str]) -> TunnelSetup {
    TunnelSetup {
        session: SessionId(1),
        device: "utun7".to_owned(),
        address: Ipv4Addr::new(10, 212, 133, 100),
        prefix_length: 32,
        mtu: 1351,
        routes: networks(routes),
    }
}

#[test]
fn the_tunnel_carries_its_own_network_when_it_holds_more_than_its_address() {
    assert_eq!(
        routes(&setup(&[
            "10.77.161.0/24",
            "211.46.114.0/24",
            "10.77.161.0/24"
        ])),
        networks(&["10.77.161.0/24", "211.46.114.0/24"])
    );

    let mut wider = setup(&["10.77.161.0/24", "10.212.133.0/24"]);
    wider.prefix_length = 24;
    assert_eq!(
        routes(&wider),
        networks(&["10.212.133.0/24", "10.77.161.0/24"])
    );
}
