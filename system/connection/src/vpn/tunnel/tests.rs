use super::*;

fn network(text: &str) -> Ipv4Network {
    let (address, prefix_length) = text.split_once('/').unwrap();
    Ipv4Network::new(address.parse().unwrap(), prefix_length.parse().unwrap()).unwrap()
}

/// Tunnel settings as a fortinet gateway gives them for a split tunnel.
fn split() -> IpInfo {
    IpInfo {
        address: Some("10.212.134.200".to_owned()),
        mtu: 1354,
        split_includes: vec![
            "10.10.0.0/255.255.0.0".to_owned(),
            "172.16.5.10/255.255.255.255".to_owned(),
        ],
        gateway: Some("203.0.113.10".to_owned()),
        ..IpInfo::default()
    }
}

fn converted(settings: &IpInfo) -> TunnelSetup {
    setup(SessionId(42), "utun5".to_owned(), settings)
        .ok()
        .unwrap()
}

fn problem(settings: &IpInfo) -> Option<TunnelProblem> {
    setup(SessionId(42), "utun5".to_owned(), settings).err()
}

#[test]
fn a_split_tunnel_is_taken_as_the_gateway_gave_it() {
    let setup = converted(&split());
    assert_eq!(setup.session, SessionId(42));
    assert_eq!(setup.device, "utun5");
    assert_eq!(setup.address, Ipv4Addr::new(10, 212, 134, 200));
    assert_eq!(setup.prefix_length, 32);
    assert_eq!(setup.mtu, 1354);
    assert_eq!(
        setup.routes,
        [network("10.10.0.0/16"), network("172.16.5.10/32")]
    );
}

#[test]
fn a_network_is_read_with_a_netmask_a_length_or_neither() {
    let mut settings = split();
    settings.split_includes = vec![
        "10.10.0.0/255.255.0.0".to_owned(),
        "10.20.0.0/16".to_owned(),
        "10.30.0.7".to_owned(),
        "10.40.1.1/24".to_owned(),
        "10.20.0.0/16".to_owned(),
    ];
    assert_eq!(
        converted(&settings).routes,
        [
            network("10.10.0.0/16"),
            network("10.20.0.0/16"),
            network("10.30.0.7/32"),
            network("10.40.1.0/24"),
        ]
    );
}

#[test]
fn the_tunnel_address_takes_the_length_of_its_netmask() {
    let mut settings = split();
    settings.netmask = Some("255.255.255.0".to_owned());
    assert_eq!(converted(&settings).prefix_length, 24);
    settings.netmask = Some(String::new());
    assert_eq!(converted(&settings).prefix_length, 32);
}

#[test]
fn a_tunnel_that_takes_all_traffic_cannot_be_used() {
    let mut settings = split();
    settings.split_includes.clear();
    settings.netmask = Some("0.0.0.0".to_owned());
    assert_eq!(problem(&settings), Some(TunnelProblem::FullTunnel));
    let mut settings = split();
    settings.split_includes.push("0.0.0.0/0.0.0.0".to_owned());
    assert_eq!(problem(&settings), Some(TunnelProblem::FullTunnel));
}

#[test]
fn the_mtu_is_taken_from_68_to_65535() {
    let mut settings = split();
    for (mtu, taken) in [
        (67, false),
        (68, true),
        (65_535, true),
        (65_536, false),
        (-1, false),
    ] {
        settings.mtu = mtu;
        let expected = if taken {
            None
        } else {
            Some(TunnelProblem::Mtu)
        };
        assert_eq!(problem(&settings), expected, "{mtu}");
    }
}

/// The problem of the split tunnel's settings once `change` changed them.
fn problem_after(change: impl FnOnce(&mut IpInfo)) -> Option<TunnelProblem> {
    let mut settings = split();
    change(&mut settings);
    problem(&settings)
}

#[test]
fn a_value_that_cannot_be_read_names_the_problem() {
    let gateway = Some(TunnelProblem::Gateway);
    assert_eq!(problem_after(|settings| settings.gateway = None), gateway);
    assert_eq!(
        problem_after(|settings| settings.gateway = Some("2001:db8::1".to_owned())),
        gateway
    );
    let address = Some(TunnelProblem::Address);
    assert_eq!(problem_after(|settings| settings.address = None), address);
    assert_eq!(
        problem_after(|settings| settings.address = Some("10.212.134".to_owned())),
        address
    );
    assert_eq!(
        problem_after(|settings| settings.netmask = Some("255.0.255.0".to_owned())),
        Some(TunnelProblem::Netmask)
    );
    for network in ["10.50.0.0/40", "10.50.0", "10.50.0.0/255.0.255.0"] {
        let network = network.to_owned();
        assert_eq!(
            problem_after(|settings| settings.split_includes.push(network)),
            Some(TunnelProblem::Network)
        );
    }
}

#[test]
fn a_tunnel_the_gateway_excluded_ipv4_networks_from_cannot_be_used() {
    assert_eq!(
        problem_after(|settings| settings.split_excludes.push("10.10.99.0/24".to_owned())),
        Some(TunnelProblem::ExcludedNetworks)
    );
}

#[test]
fn a_tunnel_that_takes_what_goes_to_the_gateway_cannot_be_used() {
    assert_eq!(
        problem_after(|settings| settings.split_includes.push("203.0.113.0/24".to_owned())),
        Some(TunnelProblem::GatewayInTunnel)
    );
}

#[test]
fn the_ipv6_networks_are_left_out() {
    let mut settings = split();
    settings.split_includes.push("2001:db8:1::/48".to_owned());
    settings.split_excludes.push("2001:db8:2::/48".to_owned());
    assert_eq!(
        converted(&settings).routes,
        [network("10.10.0.0/16"), network("172.16.5.10/32")]
    );
}
