use std::net::Ipv4Addr;

use super::*;

fn network(text: &str) -> Ipv4Network {
    let (address, prefix_length) = text.split_once('/').unwrap_or((text, "32"));
    Ipv4Network::new(address.parse().unwrap(), prefix_length.parse().unwrap()).unwrap()
}

fn networks(texts: &[&str]) -> Vec<Ipv4Network> {
    texts.iter().map(|text| network(text)).collect()
}

fn hosts(count: usize) -> Vec<Ipv4Network> {
    (0..count)
        .map(|index| {
            let [_, _, third, fourth] = u32::try_from(index).unwrap().to_be_bytes();
            Ipv4Network::host(Ipv4Addr::new(10, 0, third, fourth))
        })
        .collect()
}

#[test]
fn rules_within_the_limits_pass() {
    assert_eq!(check_exception_rules(&[], &[]), Ok(()));
    assert_eq!(
        check_exception_rules(
            &networks(&["10.20.161.0/24", "172.16.0.0/12"]),
            &networks(&[
                "10.30.161.16",
                "10.30.170.0/24",
                "11.0.0.0/8",
                "223.255.255.255"
            ]),
        ),
        Ok(())
    );
    assert_eq!(
        check_exception_rules(&hosts(MAX_RULE_ENTRIES), &hosts(MAX_RULE_ENTRIES)),
        Ok(())
    );
}

#[test]
fn an_entry_out_of_the_limits_is_refused_with_its_place() {
    let cases = [
        ("10.0.0.0/7", RuleProblem::PrefixTooShort),
        ("0.0.0.1", RuleProblem::Unroutable),
        ("127.0.0.1", RuleProblem::Unroutable),
        ("224.0.0.1", RuleProblem::Unroutable),
        ("255.255.255.255", RuleProblem::Unroutable),
        ("10.30.161.16/24", RuleProblem::HostBitsSet),
    ];
    for (entry, problem) in cases {
        let entries = networks(&["10.20.161.0/24", entry]);
        assert_eq!(entry_problem(&entries[1]), Some(problem), "{entry}");
        assert_eq!(
            check_exception_rules(&entries, &[]),
            Err(RuleRefusal {
                list: RuleList::Networks,
                index: 1,
                problem,
            }),
            "{entry}"
        );
        assert_eq!(
            check_exception_rules(&[], &entries),
            Err(RuleRefusal {
                list: RuleList::Targets,
                index: 1,
                problem,
            }),
            "{entry}"
        );
    }
}

#[test]
fn an_entry_that_shares_addresses_with_an_earlier_one_is_refused() {
    for later in ["10.20.161.0/24", "10.20.161.7", "10.20.0.0/16"] {
        let entries = networks(&["10.30.0.0/16", "10.20.161.0/24", later]);
        assert_eq!(
            check_exception_rules(&[], &entries),
            Err(RuleRefusal {
                list: RuleList::Targets,
                index: 2,
                problem: RuleProblem::Overlapping,
            }),
            "{later}"
        );
    }
    let apart = networks(&["10.20.161.0/24", "10.20.162.0/24"]);
    assert_eq!(check_exception_rules(&apart, &apart), Ok(()));
}

#[test]
fn a_list_with_more_entries_than_allowed_is_refused() {
    assert_eq!(
        check_exception_rules(&hosts(MAX_RULE_ENTRIES + 1), &[]),
        Err(RuleRefusal {
            list: RuleList::Networks,
            index: MAX_RULE_ENTRIES,
            problem: RuleProblem::TooMany,
        })
    );
}

#[test]
fn the_networks_are_checked_before_the_targets() {
    let wrong = networks(&["127.0.0.1"]);
    assert_eq!(
        check_exception_rules(&wrong, &wrong).map_err(|refusal| refusal.list),
        Err(RuleList::Networks)
    );
}
