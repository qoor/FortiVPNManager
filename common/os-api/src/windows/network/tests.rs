use super::*;

/// The name of the loopback device.
fn loopback() -> String {
    let route = routes()
        .unwrap()
        .into_iter()
        .find(|route| ipv4(&route.DestinationPrefix.Prefix) == Ipv4Addr::new(127, 0, 0, 0))
        .unwrap();
    let device = interface(route.InterfaceLuid).unwrap();
    U16CStr::from_slice_truncate(&device.Alias)
        .unwrap()
        .to_string_lossy()
}

#[test]
fn an_address_is_read_back_as_it_was_given() {
    let address = Ipv4Addr::new(10, 212, 133, 100);
    assert_eq!(ipv4(&sockaddr(address)), address);
}

#[test]
fn a_device_is_found_by_its_name() {
    luid(&loopback()).unwrap();
    assert!(luid("no such device").is_err());
}

#[test]
fn a_route_is_given_to_the_system_with_its_device_and_next_hop() {
    let device = loopback();
    let through_router = Route {
        destination: Ipv4Addr::new(192, 0, 2, 0),
        prefix_length: 24,
        device: device.clone(),
        router: Some(Ipv4Addr::LOCALHOST),
    };
    let row = forward_row(&through_router).unwrap();
    assert_eq!(
        luid_value(row.InterfaceLuid),
        luid_value(luid(&device).unwrap())
    );
    assert_eq!(
        ipv4(&row.DestinationPrefix.Prefix),
        Ipv4Addr::new(192, 0, 2, 0)
    );
    assert_eq!(row.DestinationPrefix.PrefixLength, 24);
    assert_eq!(ipv4(&row.NextHop), Ipv4Addr::LOCALHOST);
    assert_eq!(row.Metric, 0);

    let on_device = forward_row(&Route {
        router: None,
        ..through_router
    })
    .unwrap();
    assert_eq!(ipv4(&on_device.NextHop), Ipv4Addr::UNSPECIFIED);
}

#[test]
fn what_is_on_a_device_that_is_gone_counts_as_removed() {
    let gone = Route {
        destination: Ipv4Addr::new(192, 0, 2, 0),
        prefix_length: 24,
        device: "no such device".to_owned(),
        router: None,
    };
    delete_route(&gone).unwrap();
}

#[test]
fn a_watch_stops_after_it_starts() {
    Watch::start(|| {}).unwrap().stop();
}
