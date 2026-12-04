use super::*;

/// A service's IPv4 state, as the network settings hold it.
fn state(entries: &[(&str, &[&str])]) -> Values {
    entries
        .iter()
        .map(|(key, values)| {
            let value = match values {
                [value] if *key == "InterfaceName" || *key == "Router" => {
                    StoreValue::Text((*value).to_owned())
                }
                _ => StoreValue::List(
                    values
                        .iter()
                        .map(|value| StoreValue::Text((*value).to_owned()))
                        .collect(),
                ),
            };
            ((*key).to_owned(), value)
        })
        .collect()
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
