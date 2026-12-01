use std::net::Ipv4Addr;

use super::*;
use crate::protocol::encoding::{decode, encode};

fn network(address: [u8; 4], prefix_length: u8) -> Ipv4Network {
    Ipv4Network::new(Ipv4Addr::from(address), prefix_length).unwrap()
}

#[test]
fn a_network_has_at_most_32_bits_of_prefix() {
    assert!(Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 1), 32).is_some());
    assert!(Ipv4Network::new(Ipv4Addr::new(10, 0, 0, 1), 33).is_none());
    assert_eq!(
        Ipv4Network::host(Ipv4Addr::new(10, 0, 0, 1)),
        network([10, 0, 0, 1], 32)
    );
}

#[test]
fn the_network_holding_an_address_has_the_bits_after_its_prefix_cleared() {
    let holding = Ipv4Network::holding(Ipv4Addr::new(10, 20, 161, 50), 24).unwrap();
    assert_eq!(holding, network([10, 20, 161, 0], 24));
    assert!(holding.is_clean());
    assert!(!network([10, 20, 161, 50], 24).is_clean());
    assert_eq!(
        Ipv4Network::holding(Ipv4Addr::new(10, 20, 161, 50), 0),
        Some(network([0, 0, 0, 0], 0))
    );
    assert!(Ipv4Network::holding(Ipv4Addr::new(10, 20, 161, 50), 33).is_none());
}

#[test]
fn a_network_contains_the_addresses_and_networks_inside_it() {
    let outer = network([10, 20, 0, 0], 16);
    assert!(outer.contains_address(Ipv4Addr::new(10, 20, 161, 50)));
    assert!(!outer.contains_address(Ipv4Addr::new(10, 21, 0, 0)));
    assert!(outer.contains(&network([10, 20, 161, 0], 24)));
    assert!(outer.contains(&outer));
    assert!(!network([10, 20, 161, 0], 24).contains(&outer));
    assert!(network([10, 20, 161, 0], 24).overlaps(&outer));
    assert!(!network([10, 20, 161, 0], 24).overlaps(&network([10, 20, 162, 0], 24)));
    assert!(network([0, 0, 0, 0], 0).contains(&network([255, 255, 255, 255], 32)));
}

#[test]
fn a_network_is_written_with_its_address_and_prefix_by_name() {
    let written = encode(&network([10, 30, 170, 0], 24));
    assert_eq!(written, br#"{"address":"10.30.170.0","prefix_length":24}"#);
    assert_eq!(
        decode::<Ipv4Network>(&written).unwrap(),
        network([10, 30, 170, 0], 24)
    );
    for refused in [
        r#"{"address":"10.30.170.0","prefix_length":33}"#,
        r#"{"address":"10.30.170","prefix_length":24}"#,
        r#"{"address":"10.30.170.0"}"#,
        r#"{"address":"10.30.170.0","prefix_length":-1}"#,
    ] {
        assert!(
            decode::<Ipv4Network>(refused.as_bytes()).is_err(),
            "{refused}"
        );
    }
}

#[test]
fn the_lists_and_problems_of_the_rules_have_their_fixed_numbers() {
    for (list, number) in [(RuleList::Networks, 1), (RuleList::Targets, 2)] {
        assert_eq!(u8::from(list), number);
        assert_eq!(RuleList::try_from(number).unwrap(), list);
    }
    assert!(RuleList::try_from(0).is_err());
    assert!(RuleList::try_from(3).is_err());
    let problems = [
        RuleProblem::TooMany,
        RuleProblem::PrefixTooShort,
        RuleProblem::Unroutable,
        RuleProblem::HostBitsSet,
        RuleProblem::Overlapping,
    ];
    for (problem, number) in problems.into_iter().zip(1..) {
        assert_eq!(u8::from(problem), number);
        assert_eq!(RuleProblem::try_from(number).unwrap(), problem);
    }
    assert!(RuleProblem::try_from(0).is_err());
    assert!(RuleProblem::try_from(6).is_err());
}
