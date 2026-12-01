use std::net::Ipv4Addr;

use fvm_common_base::protocol::SessionId;
use fvm_system_protocol::service::TunnelDns;

use super::*;

fn network(text: &str) -> Ipv4Network {
    let (address, prefix_length) = text.split_once('/').unwrap_or((text, "32"));
    Ipv4Network::new(address.parse().unwrap(), prefix_length.parse().unwrap()).unwrap()
}

fn networks(texts: &[&str]) -> Vec<Ipv4Network> {
    texts.iter().map(|text| network(text)).collect()
}

/// Settings like the ones the company's gateway gives: its networks, and no DNS servers.
fn setup(routes: &[&str]) -> TunnelSetup {
    TunnelSetup {
        session: SessionId(1),
        device: "utun7".to_owned(),
        server: Ipv4Addr::new(211, 181, 26, 234),
        address: Ipv4Addr::new(10, 212, 133, 100),
        prefix_length: 32,
        mtu: 1351,
        routes: networks(routes),
        excluded: Vec::new(),
        dns: TunnelDns {
            servers: Vec::new(),
            domains: Vec::new(),
            split_domains: Vec::new(),
        },
    }
}

#[test]
fn the_server_goes_around_the_tunnel_only_when_the_tunnel_would_take_it() {
    assert_eq!(around(&setup(&["10.77.161.0/24", "211.46.114.0/24"])), []);
    assert_eq!(
        around(&setup(&["10.77.161.0/24", "211.181.0.0/16"])),
        networks(&["211.181.26.234"])
    );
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

#[test]
fn the_excluded_networks_go_around_the_tunnel() {
    let mut excluding = setup(&["10.0.0.0/8", "211.181.0.0/16"]);
    excluding.excluded = networks(&["10.1.2.0/24", "211.181.26.0/24"]);
    assert_eq!(
        around(&excluding),
        networks(&["10.1.2.0/24", "211.181.26.0/24"])
    );
}

#[test]
fn a_tunnel_without_dns_servers_has_no_dns_settings() {
    assert!(dns(&setup(&["10.77.161.0/24"])).is_none());
}

#[test]
fn the_gateway_s_domains_are_the_ones_its_servers_answer() {
    let mut split = setup(&["10.77.161.0/24"]);
    split.dns = TunnelDns {
        servers: vec![Ipv4Addr::new(10, 0, 0, 10)],
        domains: vec!["corp.example".to_owned()],
        split_domains: vec!["corp.example".to_owned(), "lab.example".to_owned()],
    };
    let settings = dns(&split).unwrap();
    assert_eq!(settings.servers, [Ipv4Addr::new(10, 0, 0, 10)]);
    assert_eq!(settings.search_domains, ["corp.example"]);
    assert_eq!(settings.match_domains, ["corp.example", "lab.example"]);
}
