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
            Ipv4Network::new(Ipv4Addr::new(10, 0, third, fourth), 32).unwrap()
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

const PIN: &str = "pin-sha256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3A=";

fn settings() -> SessionSettings {
    SessionSettings {
        host: "vpn.example.com".to_owned(),
        port: 443,
        username: "alice".to_owned(),
        password: "password".to_owned(),
        certificates: vec![PIN.to_owned()],
        dtls: false,
    }
}

/// The value the check of `settings` changed by `change` refuses, with the entry's place.
fn refused(change: impl FnOnce(&mut SessionSettings)) -> Option<(RequestValue, Option<usize>)> {
    let mut settings = settings();
    change(&mut settings);
    check_session_settings(&settings)
        .err()
        .map(|invalid| (invalid.value, invalid.index))
}

#[test]
fn session_settings_with_valid_values_pass() {
    assert_eq!(check_session_settings(&settings()), Ok(()));
    let mut settings = settings();
    settings.host = "203.0.113.10".to_owned();
    settings.port = 65_535;
    settings.username = "zoë kim".to_owned();
    settings.password = "pass word!€".to_owned();
    settings.certificates = Vec::new();
    assert_eq!(check_session_settings(&settings), Ok(()));
    let mut settings = self::settings();
    settings.host = format!("{}.example", "a".repeat(63));
    assert_eq!(check_session_settings(&settings), Ok(()));
}

#[test]
fn a_host_is_a_host_name_or_an_ipv4_address() {
    for host in [
        "",
        "https://vpn.example.com",
        "vpn.example.com:443",
        "vpn..example.com",
        "-vpn.example.com",
        "vpn-.example.com",
        "vpn example.com",
        "10.1.2",
        "127.1",
        "0x7f000001",
        "vpn.0x1F",
        "2001:db8::1",
    ] {
        assert_eq!(
            refused(|settings| settings.host = host.to_owned()),
            Some((RequestValue::Host, None)),
            "{host}"
        );
    }
    let long = format!(
        "{}.{}.{}.{}",
        "a".repeat(63),
        "b".repeat(63),
        "c".repeat(63),
        "d".repeat(62)
    );
    assert_eq!(long.len(), 254);
    assert_eq!(
        refused(|settings| settings.host = long),
        Some((RequestValue::Host, None))
    );
    assert_eq!(
        refused(|settings| settings.host = format!("{}.example", "a".repeat(64))),
        Some((RequestValue::Host, None))
    );
}

#[test]
fn a_port_is_not_0() {
    assert_eq!(
        refused(|settings| settings.port = 0),
        Some((RequestValue::Port, None))
    );
}

#[test]
fn a_username_and_a_password_are_not_empty_and_hold_no_control_character() {
    for text in ["", "al\nice", "al\0ice", "al\u{7f}ice", "al\u{85}ice", "\t"] {
        assert_eq!(
            refused(|settings| settings.username = text.to_owned()),
            Some((RequestValue::Username, None)),
            "{text:?}"
        );
        assert_eq!(
            refused(|settings| settings.password = text.to_owned()),
            Some((RequestValue::Password, None)),
            "{text:?}"
        );
    }
}

#[test]
fn a_certificate_is_pin_sha256_and_the_base64_of_32_bytes() {
    for certificate in [
        "sha256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3A=",
        "pin-sha256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3A",
        "pin-sha256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3B=",
        "pin-sha256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3A==",
        "pin-sha256:VU1WXtWqa2dQMFah3Sd01wcu-T+caKs4wthkccwXx3A=",
        "PIN-SHA256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3A=",
        "",
    ] {
        assert_eq!(
            refused(|settings| settings.certificates.push(certificate.to_owned())),
            Some((RequestValue::Certificate, Some(1))),
            "{certificate}"
        );
    }
}

#[test]
fn the_first_value_that_is_not_valid_is_named() {
    assert_eq!(
        refused(|settings| {
            settings.port = 0;
            settings.password = String::new();
        }),
        Some((RequestValue::Port, None))
    );
}

#[test]
fn an_otp_is_not_empty_and_holds_no_control_character() {
    assert_eq!(check_otp("123456"), Ok(()));
    assert_eq!(check_otp("abc-123"), Ok(()));
    for otp in ["", "1234\n56"] {
        assert_eq!(
            check_otp(otp).map_err(|invalid| invalid.value),
            Err(RequestValue::Otp),
            "{otp:?}"
        );
    }
}

#[test]
fn a_host_problem_names_its_kind() {
    assert_eq!(host_problem("vpn.example.com"), None);
    assert_eq!(host_problem("203.0.113.10"), None);
    assert_eq!(host_problem(""), Some(HostProblem::Empty));
    assert_eq!(
        host_problem(&format!("{}.example", "a".repeat(63)).repeat(4)),
        Some(HostProblem::TooLong)
    );
    for host in ["https://vpn.example.com", "vpn.example.com:443", "127.1"] {
        assert_eq!(
            host_problem(host),
            Some(HostProblem::NotHostNameOrIpv4Address),
            "{host}"
        );
    }
}

#[test]
fn a_text_problem_names_its_kind() {
    assert_eq!(text_problem("zoë kim"), None);
    assert_eq!(text_problem(""), Some(TextProblem::Empty));
    assert_eq!(text_problem("al\nice"), Some(TextProblem::ControlCharacter));
}

#[test]
fn a_list_check_names_every_entry_that_breaks_a_rule() {
    let refusal = |index, problem| RuleRefusal {
        list: RuleList::Targets,
        index,
        problem,
    };
    assert_eq!(
        check_list(
            RuleList::Targets,
            &networks(&["10.30.161.16", "127.0.0.1", "10.30.0.0/16", "10.0.0.0/7"]),
        ),
        [
            refusal(1, RuleProblem::Unroutable),
            refusal(2, RuleProblem::Overlapping),
            refusal(3, RuleProblem::PrefixTooShort),
        ]
    );
    assert_eq!(
        check_list(
            RuleList::Targets,
            &networks(&["10.1.2.3/16", "10.1.0.0/24"])
        ),
        [refusal(0, RuleProblem::HostBitsSet)]
    );
    assert_eq!(check_list(RuleList::Targets, &hosts(MAX_RULE_ENTRIES)), []);
}

#[test]
fn entries_past_the_limit_are_not_checked() {
    let mut entries = hosts(MAX_RULE_ENTRIES);
    entries.extend(networks(&["127.0.0.1"]));
    assert_eq!(
        check_list(RuleList::Networks, &entries),
        [RuleRefusal {
            list: RuleList::Networks,
            index: MAX_RULE_ENTRIES,
            problem: RuleProblem::TooMany,
        }]
    );
}

#[test]
fn a_list_with_more_entries_than_allowed_is_named_first() {
    let mut entries = networks(&["127.0.0.1"]);
    entries.extend(hosts(MAX_RULE_ENTRIES));
    assert_eq!(
        check_list(RuleList::Networks, &entries),
        [
            RuleRefusal {
                list: RuleList::Networks,
                index: MAX_RULE_ENTRIES,
                problem: RuleProblem::TooMany,
            },
            RuleRefusal {
                list: RuleList::Networks,
                index: 0,
                problem: RuleProblem::Unroutable,
            },
        ]
    );
}
