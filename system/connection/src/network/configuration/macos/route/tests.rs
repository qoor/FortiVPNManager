use std::net::Ipv4Addr;

use super::*;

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
