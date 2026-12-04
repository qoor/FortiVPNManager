use widestring::U16CStr;

use super::*;

/// The name of the loopback device.
fn loopback() -> String {
    let route = ipv4_forward_table()
        .unwrap()
        .into_iter()
        .find(|route| ipv4(&route.DestinationPrefix.Prefix) == Ipv4Addr::new(127, 0, 0, 0))
        .unwrap();
    let device = interface_entry(route.InterfaceLuid).unwrap();
    U16CStr::from_slice_truncate(&device.Alias)
        .unwrap()
        .to_string_lossy()
}

#[test]
fn a_device_is_found_by_its_name() {
    interface_luid(&loopback()).unwrap();
    assert!(interface_luid("no such device").is_err());
}
