use super::*;

fn network(text: &str) -> Ipv4Network {
    let (address, prefix_length) = text.split_once('/').unwrap_or((text, "32"));
    Ipv4Network::new(address.parse().unwrap(), prefix_length.parse().unwrap()).unwrap()
}

fn networks(texts: &[&str]) -> Vec<Ipv4Network> {
    texts.iter().map(|text| network(text)).collect()
}

/// The device on `10.20.161.0/24` at `.50`, with the router at `.1`.
fn office() -> PrimaryNetwork {
    PrimaryNetwork {
        device: "en0".to_owned(),
        name: "Ethernet".to_owned(),
        address: Ipv4Addr::new(10, 20, 161, 50),
        prefix_length: 24,
        router: Ipv4Addr::new(10, 20, 161, 1),
    }
}

fn rules(entries: &[(u32, &[&str], &[&str])]) -> BTreeMap<u32, Rules> {
    entries
        .iter()
        .map(|(user, networks_, targets)| {
            let rules = Rules {
                networks: networks(networks_),
                targets: networks(targets),
            };
            (*user, rules)
        })
        .collect()
}

fn destinations(routes: &[ExceptionRoute]) -> Vec<String> {
    routes
        .iter()
        .map(|route| route.destination.to_string())
        .collect()
}

#[test]
fn the_targets_of_the_rules_go_through_the_router_while_a_tunnel_is_up() {
    let rules = rules(&[(
        501,
        &["10.20.161.0/24"],
        &["10.30.161.16", "10.30.170.0/24"],
    )]);
    let routes = wanted(&[], true, &rules, Some(&office())).routes;
    assert_eq!(destinations(&routes), ["10.30.161.16/32", "10.30.170.0/24"]);
    assert!(routes.iter().all(|route| route.router == office().router));
    assert!(routes.iter().all(|route| route.device == "en0"));
    assert_eq!(wanted(&[], false, &rules, Some(&office())).routes, []);
}

#[test]
fn the_rules_apply_only_on_their_networks() {
    let rules = rules(&[
        (501, &["10.99.0.0/16"], &["10.30.161.16"]),
        (502, &["10.20.0.0/16"], &["10.30.170.0/24"]),
    ]);
    let routes = wanted(&[], true, &rules, Some(&office())).routes;
    assert_eq!(destinations(&routes), ["10.30.170.0/24"]);
    assert_eq!(
        targets(&rules, Ipv4Addr::new(10, 99, 1, 1)),
        networks(&["10.30.161.16"])
    );
}

#[test]
fn the_networks_around_a_tunnel_go_through_the_router_with_or_without_rules() {
    let around = networks(&["10.88.0.0/16", "203.0.113.10"]);
    let routes = wanted(&around, true, &BTreeMap::new(), Some(&office())).routes;
    assert_eq!(destinations(&routes), ["10.88.0.0/16", "203.0.113.10/32"]);
}

#[test]
fn a_network_wanted_twice_gets_one_route_and_one_on_the_device_s_own_network_none() {
    let rules = rules(&[
        (501, &["10.20.161.0/24"], &["10.20.161.7", "10.30.161.16"]),
        (502, &["10.20.161.0/24"], &["10.30.161.16", "10.20.161.7"]),
    ]);
    let around = networks(&["10.30.161.16", "10.20.161.0/25"]);
    let wanted = wanted(&around, true, &rules, Some(&office()));
    assert_eq!(destinations(&wanted.routes), ["10.30.161.16/32"]);
    assert_eq!(
        wanted.on_own_network,
        networks(&["10.20.161.0/25", "10.20.161.7"])
    );
}

#[test]
fn nothing_is_wanted_without_a_network() {
    let rules = rules(&[(501, &["10.20.161.0/24"], &["10.30.161.16"])]);
    let around = networks(&["10.88.0.0/16"]);
    let wanted = wanted(&around, true, &rules, None);
    assert_eq!(wanted.routes, []);
    assert_eq!(wanted.on_own_network, []);
}

#[test]
fn the_changes_remove_what_is_not_wanted_and_add_what_is_missing() {
    let route = |destination: &str, router: [u8; 4]| ExceptionRoute {
        destination: network(destination),
        router: Ipv4Addr::from(router),
        device: "en0".to_owned(),
    };
    let held = [
        route("10.30.161.16", [10, 20, 161, 1]),
        route("10.30.170.0/24", [10, 20, 161, 1]),
    ];
    let asked = [
        route("10.30.161.16", [10, 71, 161, 254]),
        route("10.30.170.0/24", [10, 20, 161, 1]),
        route("10.30.171.0/24", [10, 20, 161, 1]),
    ];
    let found = changes(&held, &asked);
    assert_eq!(found.remove, [held[0].clone()]);
    assert_eq!(found.add, [asked[0].clone(), asked[2].clone()]);
    assert!(!found.is_empty());
    assert!(changes(&asked, &asked).is_empty());
}

#[test]
fn a_route_or_the_device_s_own_network_covers_the_networks_inside() {
    let routes = [ExceptionRoute {
        destination: network("10.30.0.0/16"),
        router: Ipv4Addr::new(10, 20, 161, 1),
        device: "en0".to_owned(),
    }];
    assert!(covers(&routes, &[], network("10.30.0.0/16")));
    assert!(covers(&routes, &[], network("10.30.170.0/24")));
    assert!(!covers(&routes, &[], network("10.0.0.0/8")));
    assert!(!covers(&routes, &[], network("10.31.0.0/24")));
    let on_own_network = networks(&["10.20.161.0/24"]);
    assert!(covers(&[], &on_own_network, network("10.20.161.128/25")));
    assert!(!covers(&[], &on_own_network, network("10.20.0.0/16")));
    assert!(!covers(&[], &[], network("10.30.170.0/24")));
}

#[test]
fn the_device_s_own_network_has_the_bits_after_its_prefix_cleared() {
    assert_eq!(own_network(&office()), network("10.20.161.0/24"));
}
