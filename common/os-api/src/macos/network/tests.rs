use std::sync::mpsc;

use super::*;

/// A service's IPv4 state, as the network settings hold it.
fn state(entries: &[(&str, &[&str])]) -> Values {
    let entries: Vec<(CFString, CFType)> = entries
        .iter()
        .map(|(key, values)| {
            let value = match values {
                [value] if *key == "InterfaceName" || *key == "Router" => {
                    CFString::new(value).as_CFType()
                }
                _ => {
                    let values: Vec<CFString> =
                        values.iter().map(|value| CFString::new(value)).collect();
                    CFArray::from_CFTypes(&values).as_CFType()
                }
            };
            (CFString::new(key), value)
        })
        .collect();
    CFDictionary::from_CFType_pairs(&entries).to_untyped()
}

fn ethernet() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        ("InterfaceName", &["en0"]),
        ("Router", &["10.71.161.254"]),
        ("Addresses", &["10.71.161.20"]),
        ("SubnetMasks", &["255.255.255.0"]),
    ]
}

#[test]
fn a_mask_gives_its_prefix_when_its_bits_are_all_at_the_front() {
    assert_eq!(prefix_length(Ipv4Addr::new(255, 255, 255, 0)), Some(24));
    assert_eq!(prefix_length(Ipv4Addr::BROADCAST), Some(32));
    assert_eq!(prefix_length(Ipv4Addr::UNSPECIFIED), Some(0));
    assert_eq!(prefix_length(Ipv4Addr::new(255, 0, 255, 0)), None);
}

#[test]
fn a_host_route_is_named_as_a_host_and_a_network_route_with_its_prefix() {
    let route = |prefix_length| Route {
        destination: Ipv4Addr::new(10, 30, 161, 16),
        prefix_length,
        device: "lo0".to_owned(),
        router: None,
    };
    assert_eq!(destination_arguments(&route(32)), ["-host", "10.30.161.16"]);
    assert_eq!(
        destination_arguments(&route(24)),
        ["-net", "10.30.161.16/24"]
    );
}

#[test]
fn a_service_s_ipv4_state_gives_its_network() {
    assert_eq!(
        network_of(&state(&ethernet())),
        Some(PrimaryNetwork {
            device: "en0".to_owned(),
            name: "en0".to_owned(),
            address: Ipv4Addr::new(10, 71, 161, 20),
            prefix_length: 24,
            router: Ipv4Addr::new(10, 71, 161, 254),
        })
    );
    for missing in ["InterfaceName", "Router", "Addresses", "SubnetMasks"] {
        let mut entries = ethernet();
        entries.retain(|(key, _)| *key != missing);
        assert_eq!(network_of(&state(&entries)), None, "{missing}");
    }
    let mut entries = ethernet();
    entries[3] = ("SubnetMasks", &["255.0.255.0"]);
    assert_eq!(network_of(&state(&entries)), None);
}

#[test]
fn the_route_the_table_shows_gives_its_gateway_and_flags() {
    let cloned = "   route to: 211.181.26.234\n\
                  destination: 211.181.26.234\n    gateway: 10.71.161.254\n  interface: en0\n\
                        flags: <UP,GATEWAY,HOST,DONE,WASCLONED,IFSCOPE,IFREF,GLOBAL>\n";
    let found_cloned = found(cloned);
    assert_eq!(found_cloned.gateway, "10.71.161.254");
    assert!(found_cloned.flags.contains("WASCLONED"));

    let on_device = "   route to: 192.0.2.1\ndestination: 192.0.2.0\n       mask: 255.255.255.0\n\
                         gateway: index: 1\n  interface: lo0\n\
                           flags: <UP,GATEWAY,DONE,STATIC,PRCLONING>\n";
    let found_on_device = found(on_device);
    assert_eq!(found_on_device.gateway, "index: 1");
    assert!(!found_on_device.flags.contains("WASCLONED"));

    assert_eq!(found("").gateway, "");
}

#[test]
fn the_dns_settings_hold_the_servers_and_the_domains() {
    let dns = Dns {
        servers: vec![Ipv4Addr::new(10, 0, 0, 10), Ipv4Addr::new(10, 0, 0, 11)],
        search_domains: vec!["corp.example".to_owned()],
        match_domains: vec!["corp.example".to_owned(), "lab.example".to_owned()],
    };
    let entity = dns_entity(&dns);
    assert_eq!(
        strings(&entity, "ServerAddresses").unwrap(),
        ["10.0.0.10", "10.0.0.11"]
    );
    assert_eq!(strings(&entity, "SearchDomains").unwrap(), ["corp.example"]);
    assert_eq!(
        strings(&entity, "SupplementalMatchDomains").unwrap(),
        ["corp.example", "lab.example"]
    );

    let servers_only = dns_entity(&Dns {
        search_domains: Vec::new(),
        match_domains: Vec::new(),
        ..dns
    });
    assert!(strings(&servers_only, "SearchDomains").is_none());
    assert!(strings(&servers_only, "SupplementalMatchDomains").is_none());
}

#[test]
fn a_watch_stops_at_once_after_it_starts() {
    Watch::start(|| {}).unwrap().stop();
}

#[test]
#[ignore = "needs someone to unplug the network the device is on, or remove its device"]
fn a_change_of_the_network_the_device_is_on_is_told() {
    let (told, tell) = mpsc::channel();
    let watch = Watch::start(move || {
        let _ = told.send(());
    })
    .unwrap();
    let first = primary_network().unwrap().unwrap();
    println!("on {first:?}: unplug its cable or remove its device");
    loop {
        tell.recv().unwrap();
        let now = primary_network().unwrap();
        println!("told of a change, now on {now:?}");
        let moved = now
            .as_ref()
            .is_none_or(|now| (&now.device, now.router) != (&first.device, first.router));
        if moved {
            break;
        }
    }
    watch.stop();
}
