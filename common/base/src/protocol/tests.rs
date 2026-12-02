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

#[test]
fn the_values_of_a_vpn_refusal_have_their_fixed_numbers() {
    let reasons = [
        RefusalReason::InvalidValue,
        RefusalReason::OtherSession,
        RefusalReason::SessionUnavailable,
    ];
    for (reason, number) in reasons.into_iter().zip(1..) {
        assert_eq!(u8::from(reason), number);
        assert_eq!(RefusalReason::try_from(number).unwrap(), reason);
    }
    assert!(RefusalReason::try_from(0).is_err());
    assert!(RefusalReason::try_from(4).is_err());
    let values = [
        RequestValue::Host,
        RequestValue::Port,
        RequestValue::Realm,
        RequestValue::Username,
        RequestValue::Password,
        RequestValue::Certificate,
        RequestValue::Otp,
    ];
    for (value, number) in values.into_iter().zip(1..) {
        assert_eq!(u8::from(value), number);
        assert_eq!(RequestValue::try_from(number).unwrap(), value);
    }
    assert!(RequestValue::try_from(0).is_err());
    assert!(RequestValue::try_from(8).is_err());
}

#[test]
fn the_values_of_an_update_refusal_have_their_fixed_numbers() {
    let reasons = [
        UpdateRefusalReason::InvalidValue,
        UpdateRefusalReason::Unreadable,
        UpdateRefusalReason::SignatureInvalid,
        UpdateRefusalReason::ChecksumMismatch,
        UpdateRefusalReason::VersionNotNewer,
        UpdateRefusalReason::Installing,
        UpdateRefusalReason::NothingPrepared,
        UpdateRefusalReason::HelperFailed,
        UpdateRefusalReason::RequestPending,
    ];
    for (reason, number) in reasons.into_iter().zip(1..) {
        assert_eq!(u8::from(reason), number);
        assert_eq!(UpdateRefusalReason::try_from(number).unwrap(), reason);
    }
    assert!(UpdateRefusalReason::try_from(0).is_err());
    assert!(UpdateRefusalReason::try_from(10).is_err());
    let files = [
        UpdateFile::Installer,
        UpdateFile::Checksums,
        UpdateFile::Signature,
    ];
    for (file, number) in files.into_iter().zip(1..) {
        assert_eq!(u8::from(file), number);
        assert_eq!(UpdateFile::try_from(number).unwrap(), file);
    }
    assert!(UpdateFile::try_from(0).is_err());
    assert!(UpdateFile::try_from(4).is_err());
}

#[test]
fn a_version_is_three_numbers_without_leading_zeros() {
    assert_eq!(
        Version::parse("26.10.0"),
        Some(Version {
            major: 26,
            minor: 10,
            patch: 0
        })
    );
    for refused in [
        "",
        "26",
        "26.2",
        "26.2.0.1",
        "26.02.0",
        "26.2.x",
        "26..0",
        "v26.2.0",
        " 26.2.0",
        "26.2.+1",
        "26.2.4294967296",
    ] {
        assert!(Version::parse(refused).is_none(), "{refused:?}");
    }
}

#[test]
fn versions_are_ordered_by_their_numbers() {
    let version = |text| Version::parse(text).unwrap();
    assert!(version("26.10.0") > version("26.9.0"));
    assert!(version("27.0.0") > version("26.99.99"));
    assert!(version("26.2.1") > version("26.2.0"));
    assert_eq!(version("26.2.0"), version("26.2.0"));
}

#[test]
fn a_version_is_written_as_its_text() {
    let response = PreparedUpdateReadResponse {
        version: Version::parse("26.3.0"),
    };
    let written = encode(&response);
    assert_eq!(written, br#"{"version":"26.3.0"}"#);
    assert_eq!(
        decode::<PreparedUpdateReadResponse>(&written)
            .unwrap()
            .version,
        response.version
    );
    for refused in [
        &br#"{"version":"26.3"}"#[..],
        br#"{"version":26}"#,
        br#"{"version":{"major":26,"minor":3,"patch":0}}"#,
    ] {
        assert!(decode::<PreparedUpdateReadResponse>(refused).is_err());
    }
}

#[test]
fn the_states_and_stages_of_a_session_have_their_fixed_numbers() {
    let states = [
        SessionState::Connecting,
        SessionState::Connected,
        SessionState::Stopping,
    ];
    for (state, number) in states.into_iter().zip(1..) {
        assert_eq!(u8::from(state), number);
        assert_eq!(SessionState::try_from(number).unwrap(), state);
    }
    assert!(SessionState::try_from(0).is_err());
    assert!(SessionState::try_from(4).is_err());
    let reached = [
        SessionStage::Started,
        SessionStage::GatewayConnected,
        SessionStage::OtpPrompted,
        SessionStage::Authenticated,
        SessionStage::Connected,
    ];
    for (stage, number) in reached.into_iter().zip(0..) {
        assert_eq!(u8::from(stage), number);
        assert_eq!(SessionStage::try_from(number).unwrap(), stage);
    }
    assert!(SessionStage::try_from(5).is_err());
}

#[test]
fn the_routes_of_the_traffic_have_their_fixed_numbers() {
    let routes = [TunnelRoute::Kept, TunnelRoute::Changed, TunnelRoute::Lost];
    for (route, number) in routes.into_iter().zip(1..) {
        assert_eq!(u8::from(route), number);
        assert_eq!(TunnelRoute::try_from(number).unwrap(), route);
    }
    assert!(TunnelRoute::try_from(0).is_err());
    assert!(TunnelRoute::try_from(4).is_err());
}

#[test]
fn the_values_of_a_connection_result_have_their_fixed_numbers() {
    let ends = [
        ConnectEnd::Connected,
        ConnectEnd::Failed,
        ConnectEnd::Cancelled,
    ];
    for (end, number) in ends.into_iter().zip(1..) {
        assert_eq!(u8::from(end), number);
        assert_eq!(ConnectEnd::try_from(number).unwrap(), end);
    }
    assert!(ConnectEnd::try_from(0).is_err());
    assert!(ConnectEnd::try_from(4).is_err());
}

#[test]
fn the_values_of_a_session_end_have_their_fixed_numbers() {
    let ended_by = [EndedBy::OpenConnect, EndedBy::Request, EndedBy::Helper];
    for (who, number) in ended_by.into_iter().zip(1..) {
        assert_eq!(u8::from(who), number);
        assert_eq!(EndedBy::try_from(number).unwrap(), who);
    }
    assert!(EndedBy::try_from(0).is_err());
    assert!(EndedBy::try_from(4).is_err());
    for (credential, number) in [(Credential::Password, 1), (Credential::Otp, 2)] {
        assert_eq!(u8::from(credential), number);
        assert_eq!(Credential::try_from(number).unwrap(), credential);
    }
    assert!(Credential::try_from(0).is_err());
    assert!(Credential::try_from(3).is_err());
    let problems = [
        TunnelProblem::Address,
        TunnelProblem::Netmask,
        TunnelProblem::Mtu,
        TunnelProblem::Network,
        TunnelProblem::FullTunnel,
        TunnelProblem::DnsServer,
        TunnelProblem::Gateway,
    ];
    for (problem, number) in problems.into_iter().zip(1..) {
        assert_eq!(u8::from(problem), number);
        assert_eq!(TunnelProblem::try_from(number).unwrap(), problem);
    }
    assert!(TunnelProblem::try_from(0).is_err());
    assert!(TunnelProblem::try_from(8).is_err());
    let steps = [
        TunnelSetupStep::Network,
        TunnelSetupStep::Device,
        TunnelSetupStep::ExceptionRoutes,
        TunnelSetupStep::TunnelRoutes,
        TunnelSetupStep::Dns,
    ];
    for (step, number) in steps.into_iter().zip(1..) {
        assert_eq!(u8::from(step), number);
        assert_eq!(TunnelSetupStep::try_from(number).unwrap(), step);
    }
    assert!(TunnelSetupStep::try_from(0).is_err());
    assert!(TunnelSetupStep::try_from(6).is_err());
}

fn connected_result() -> ConnectResult {
    ConnectResult {
        outcome: ConnectEnd::Connected,
        tunnel: Some(ConnectedTunnel {
            address: Ipv4Addr::new(10, 212, 134, 200),
            since: 1_795_943_405_161,
        }),
    }
}

fn end_facts() -> SessionEndFacts {
    SessionEndFacts {
        stage: SessionStage::Connected,
        ended_by: EndedBy::Helper,
        asked_again: Some(Credential::Otp),
        rejected_certificate: Some(
            "pin-sha256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3A=".to_owned(),
        ),
        device_failed: false,
        tunnel_problem: Some(TunnelProblem::FullTunnel),
        setup_failure: Some(TunnelSetupStep::Dns),
        detached: false,
        code: Some(-32),
    }
}

#[test]
fn each_kind_of_vpn_state_change_has_its_fixed_form() {
    let tunnel = r#"{"outcome":1,"tunnel":{"address":"10.212.134.200","since":1795943405161}}"#;
    let end = r#"{"stage":4,"ended_by":3,"asked_again":2,"rejected_certificate":"pin-sha256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3A=","device_failed":false,"tunnel_problem":5,"setup_failure":5,"detached":false,"code":-32}"#;
    for (change, form) in [
        (
            VpnChange::Progressed(SessionStage::GatewayConnected),
            r#"{"session":43,"kind":1,"stage":1}"#.to_owned(),
        ),
        (
            VpnChange::Connected(connected_result()),
            format!(r#"{{"session":43,"kind":2,"result":{tunnel}}}"#),
        ),
        (
            VpnChange::Refreshed {
                replaced: SessionId(42),
                result: ConnectResult {
                    outcome: ConnectEnd::Cancelled,
                    tunnel: None,
                },
            },
            r#"{"session":43,"kind":3,"result":{"outcome":3,"tunnel":null},"replaced":42}"#
                .to_owned(),
        ),
        (
            VpnChange::Ended(end_facts()),
            format!(r#"{{"session":43,"kind":4,"end":{end}}}"#),
        ),
        (
            VpnChange::RouteChanged(TunnelRoute::Changed),
            r#"{"session":43,"kind":5,"route":2}"#.to_owned(),
        ),
    ] {
        let change = VpnStateChange {
            session: SessionId(43),
            change,
        };
        assert_eq!(String::from_utf8(encode(&change)).unwrap(), form);
        assert_eq!(decode::<VpnStateChange>(form.as_bytes()).unwrap(), change);
    }
}

#[test]
fn a_vpn_state_change_without_the_values_of_its_kind_is_refused() {
    let result = r#"{"outcome":2,"tunnel":null}"#;
    for refused in [
        r#"{"session":43,"kind":0,"stage":1}"#.to_owned(),
        r#"{"session":43,"kind":6,"stage":1}"#.to_owned(),
        r#"{"session":43,"kind":5}"#.to_owned(),
        r#"{"session":43,"kind":5,"stage":1,"route":2}"#.to_owned(),
        r#"{"session":43,"kind":1,"stage":1,"route":2}"#.to_owned(),
        r#"{"session":43,"kind":5,"route":4}"#.to_owned(),
        r#"{"session":43,"kind":1}"#.to_owned(),
        format!(r#"{{"session":43,"kind":1,"stage":1,"result":{result}}}"#),
        format!(r#"{{"session":43,"kind":2,"stage":1,"result":{result}}}"#),
        format!(r#"{{"session":43,"kind":3,"result":{result}}}"#),
        r#"{"session":43,"kind":4}"#.to_owned(),
        r#"{"kind":1,"stage":1}"#.to_owned(),
        r#"{"session":43,"kind":1,"stage":1,"later":1}"#.to_owned(),
    ] {
        assert!(
            decode::<VpnStateChange>(refused.as_bytes()).is_err(),
            "{refused}"
        );
    }
}
