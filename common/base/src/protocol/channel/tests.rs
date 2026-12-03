use std::net::Ipv4Addr;

use super::*;
use crate::protocol::{
    AppQuitRequest, AppQuitResponse, ConnectRequest, ConnectResponse, ConnectedTunnel,
    DeviceNetwork, DisconnectRequest, DisconnectResponse, ExceptionRouteStateChange,
    ExceptionRulesReadRequest, ExceptionRulesReadResponse, ExceptionRulesWriteRequest,
    ExceptionRulesWriteResponse, HelperStopping, Ipv4Network, ListedSession, LogLevel, LogSource,
    OtpSubmission, OtpSubmissionResponse, PreparedUpdateDiscardRequest,
    PreparedUpdateDiscardResponse, PreparedUpdateReadRequest, PreparedUpdateReadResponse,
    RefreshRequest, RefreshResponse, RefusalReason, RequestValue, RuleList, RuleProblem,
    RuleRefusal, SessionId, SessionListRequest, SessionListResponse, SessionSettings, SessionStage,
    SessionState, UpdateFile, UpdateInstallRequest, UpdateInstallResponse, UpdatePrepareRequest,
    UpdatePrepareResponse, UpdateRefusal, UpdateRefusalReason, Version, VpnChange, VpnRefusal,
    VpnStateChange,
};

const SETTINGS: &str = r#"{"host":"vpn.example.com","port":443,"username":"alice","password":"password","certificates":["pin-sha256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3A="],"dtls":false}"#;

const LINE: &str =
    r#"{"time":1795943405161,"session":1795943400,"source":1,"level":1,"text":"Connected"}"#;

fn settings() -> SessionSettings {
    SessionSettings {
        host: "vpn.example.com".to_owned(),
        port: 443,
        username: "alice".to_owned(),
        password: "password".to_owned(),
        certificates: vec!["pin-sha256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3A=".to_owned()],
        dtls: false,
    }
}

fn requests() -> Vec<AppRequest> {
    vec![
        AppRequest::Connect(ConnectRequest {
            settings: settings(),
        }),
        AppRequest::Refresh(RefreshRequest {
            replacing: SessionId(288_936_000),
            settings: SessionSettings {
                dtls: true,
                ..settings()
            },
        }),
        AppRequest::Disconnect(DisconnectRequest {
            session: SessionId(288_936_000),
        }),
        AppRequest::SubmitOtp(OtpSubmission {
            session: SessionId(288_936_001),
            otp: "123456".to_owned(),
        }),
        AppRequest::ListSessions(SessionListRequest {}),
        AppRequest::ReadExceptionRules(ExceptionRulesReadRequest {}),
        AppRequest::WriteExceptionRules(ExceptionRulesWriteRequest {
            networks: vec![Ipv4Network::new(Ipv4Addr::new(10, 20, 161, 0), 24).unwrap()],
            targets: vec![Ipv4Network::new(Ipv4Addr::new(10, 30, 161, 16), 32).unwrap()],
        }),
        AppRequest::PrepareUpdate(UpdatePrepareRequest {
            installer: "/Users/alice/Downloads/FortiVPNManager-26.3.0.pkg".to_owned(),
            checksums: "/Users/alice/Downloads/SHA256SUMS.txt".to_owned(),
            signature: "/Users/alice/Downloads/SHA256SUMS.txt.sig".to_owned(),
        }),
        AppRequest::InstallUpdate(UpdateInstallRequest { install: u64::MAX }),
        AppRequest::ReadPreparedUpdate(PreparedUpdateReadRequest {}),
        AppRequest::DiscardPreparedUpdate(PreparedUpdateDiscardRequest {}),
        AppRequest::Quit(AppQuitRequest {}),
    ]
}

fn responses() -> Vec<AppResponse> {
    vec![
        AppResponse::Connect(ConnectResponse {
            session: Some(SessionId(288_936_001)),
            refusal: None,
        }),
        AppResponse::Refresh(RefreshResponse {
            session: None,
            refusal: Some(VpnRefusal {
                reason: RefusalReason::InvalidValue,
                value: Some(RequestValue::Certificate),
                index: Some(1),
            }),
        }),
        AppResponse::Disconnect(DisconnectResponse { refusal: None }),
        AppResponse::SubmitOtp(OtpSubmissionResponse {
            refusal: Some(VpnRefusal {
                reason: RefusalReason::SessionUnavailable,
                value: None,
                index: None,
            }),
        }),
        AppResponse::ListSessions(SessionListResponse {
            sessions: vec![
                ListedSession {
                    session: SessionId(288_936_000),
                    state: SessionState::Connected,
                    tunnel: Some(ConnectedTunnel {
                        address: Ipv4Addr::new(10, 212, 134, 200),
                        since: 1_795_943_405_161,
                    }),
                },
                ListedSession {
                    session: SessionId(288_936_001),
                    state: SessionState::Connecting,
                    tunnel: None,
                },
            ],
        }),
        AppResponse::ReadExceptionRules(ExceptionRulesReadResponse {
            networks: Vec::new(),
            targets: vec![Ipv4Network::new(Ipv4Addr::new(10, 30, 161, 16), 32).unwrap()],
            state: route_state(),
        }),
        AppResponse::WriteExceptionRules(ExceptionRulesWriteResponse {
            refusal: Some(RuleRefusal {
                list: RuleList::Targets,
                index: 3,
                problem: RuleProblem::Overlapping,
            }),
        }),
        AppResponse::PrepareUpdate(UpdatePrepareResponse {
            version: None,
            refusal: Some(UpdateRefusal {
                reason: UpdateRefusalReason::Unreadable,
                file: Some(UpdateFile::Signature),
            }),
        }),
        AppResponse::InstallUpdate(UpdateInstallResponse {
            installer: Some(4120),
            refusal: None,
        }),
        AppResponse::ReadPreparedUpdate(PreparedUpdateReadResponse {
            version: Some(Version {
                major: 26,
                minor: 10,
                patch: 0,
            }),
        }),
        AppResponse::DiscardPreparedUpdate(PreparedUpdateDiscardResponse {
            refusal: Some(UpdateRefusal {
                reason: UpdateRefusalReason::Installing,
                file: None,
            }),
        }),
        AppResponse::Quit(AppQuitResponse {}),
    ]
}

fn route_state() -> ExceptionRouteStateChange {
    ExceptionRouteStateChange {
        network: Some(DeviceNetwork {
            name: "Wi-Fi".to_owned(),
            address: Ipv4Addr::new(10, 20, 161, 50),
            network: Ipv4Network::new(Ipv4Addr::new(10, 20, 161, 0), 24).unwrap(),
            router: Ipv4Addr::new(10, 20, 161, 1),
        }),
        failed: vec![Ipv4Network::new(Ipv4Addr::new(10, 30, 170, 0), 24).unwrap()],
    }
}

/// The bytes the Helper sends for a message that was read.
fn sent_again(message: &HelperMessage) -> Vec<u8> {
    match message {
        HelperMessage::Response { sequence, response } => {
            HelperMessage::encode_response(*sequence, response)
        }
        HelperMessage::StateChange(change) => HelperMessage::encode_state_change(change),
        HelperMessage::Log(line) => HelperMessage::encode_log(line),
    }
}

#[test]
fn the_kinds_of_request_have_their_fixed_numbers() {
    let numbers: Vec<u8> = requests()
        .iter()
        .map(|request| request.kind().number())
        .collect();
    assert_eq!(numbers, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    for number in 1..=12 {
        assert_eq!(
            RequestKind::from_number(number).map(RequestKind::number),
            Some(number)
        );
    }
    assert!(RequestKind::from_number(0).is_none());
    assert!(RequestKind::from_number(13).is_none());
}

#[test]
fn an_answer_has_the_kind_of_the_request_it_answers() {
    for (request, response) in requests().iter().zip(responses()) {
        assert_eq!(request.kind().number(), response.kind().number());
    }
}

#[test]
fn a_request_of_version_1_has_its_fixed_form() {
    assert_eq!(
        AppMessage::encode(
            7,
            &AppRequest::Connect(ConnectRequest {
                settings: settings()
            })
        ),
        format!(r#"{{"channel":1,"sequence":7,"kind":1,"body":{{"settings":{SETTINGS}}}}}"#)
            .as_bytes()
    );
    assert_eq!(
        AppMessage::encode(u64::MAX, &AppRequest::Quit(AppQuitRequest {})),
        br#"{"channel":1,"sequence":18446744073709551615,"kind":12,"body":{}}"#
    );
}

#[test]
fn every_request_is_read_as_it_was_sent() {
    for (request, sequence) in requests().iter().zip(1..) {
        let sent = AppMessage::encode(sequence, request);
        let read = AppMessage::decode(&sent).unwrap();
        assert_eq!(AppMessage::encode(read.sequence, &read.request), sent);
    }
}

#[test]
fn an_answer_of_version_1_has_its_fixed_form() {
    assert_eq!(
        HelperMessage::encode_response(
            7,
            &AppResponse::SubmitOtp(OtpSubmissionResponse { refusal: None })
        ),
        br#"{"channel":1,"sequence":7,"kind":4,"body":{"refusal":null}}"#
    );
}

#[test]
fn an_update_answer_of_version_1_has_its_fixed_form() {
    assert_eq!(
        HelperMessage::encode_response(
            7,
            &AppResponse::PrepareUpdate(UpdatePrepareResponse {
                version: Some(Version {
                    major: 26,
                    minor: 3,
                    patch: 0,
                }),
                refusal: None,
            })
        ),
        br#"{"channel":1,"sequence":7,"kind":8,"body":{"version":"26.3.0","refusal":null}}"#
    );
    assert_eq!(
        HelperMessage::encode_response(
            8,
            &AppResponse::InstallUpdate(UpdateInstallResponse {
                installer: None,
                refusal: Some(UpdateRefusal {
                    reason: UpdateRefusalReason::RequestPending,
                    file: None,
                }),
            })
        ),
        br#"{"channel":1,"sequence":8,"kind":9,"body":{"installer":null,"refusal":{"reason":9,"file":null}}}"#
    );
}

#[test]
fn every_answer_is_read_as_it_was_sent() {
    for (response, sequence) in responses().iter().zip(1..) {
        let sent = HelperMessage::encode_response(sequence, response);
        let read = HelperMessage::decode(&sent).unwrap();
        assert_eq!(sent_again(&read), sent);
    }
}

#[test]
fn the_state_changes_of_version_1_have_their_fixed_forms() {
    for (change, form) in [
        (
            StateChange::Vpn(VpnStateChange {
                session: SessionId(288_936_001),
                change: VpnChange::Progressed(SessionStage::OtpPrompted),
            }),
            &br#"{"channel":2,"kind":1,"body":{"session":288936001,"kind":1,"stage":2}}"#[..],
        ),
        (
            StateChange::ExceptionRoute(ExceptionRouteStateChange::default()),
            br#"{"channel":2,"kind":2,"body":{"network":null,"failed":[]}}"#,
        ),
        (
            StateChange::HelperStopping(HelperStopping {}),
            br#"{"channel":2,"kind":3,"body":{}}"#,
        ),
    ] {
        assert_eq!(HelperMessage::encode_state_change(&change), form);
        let read = HelperMessage::decode(form).unwrap();
        assert_eq!(sent_again(&read), form);
    }
}

#[test]
fn a_recorded_line_of_version_1_has_its_fixed_form() {
    let form = format!(r#"{{"channel":3,"body":{LINE}}}"#);
    let line = LogLine {
        time: 1_795_943_405_161,
        session: SessionId(1_795_943_400),
        source: LogSource::Vpn,
        level: LogLevel::Info,
        text: "Connected".to_owned(),
    };
    assert_eq!(HelperMessage::encode_log(&line), form.as_bytes());
    for form in [
        form.replace("1795943405161", "253402207200000"),
        form,
        r#"{"channel":3,"body":{"time":0,"session":0,"source":2,"level":2,"text":""}}"#.to_owned(),
    ] {
        let read = HelperMessage::decode(form.as_bytes()).unwrap();
        assert_eq!(sent_again(&read), form.as_bytes());
    }
}

#[test]
fn a_recorded_line_the_helper_may_not_send_is_refused() {
    for message in [
        r#"{"channel":3}"#.to_owned(),
        format!(r#"{{"channel":3,"kind":1,"body":{LINE}}}"#),
        format!(r#"{{"channel":3,"sequence":1,"body":{LINE}}}"#),
        format!(r#"{{"channel":3,"sequence":null,"body":{LINE}}}"#),
        format!(r#"{{"channel":3,"kind":null,"body":{LINE}}}"#),
        format!(r#"{{"channel":3,"body":{LINE},"later":1}}"#),
    ] {
        assert!(
            HelperMessage::decode(message.as_bytes()).is_err(),
            "{message}"
        );
    }
    for (valid, changed) in [
        (r#""source":1"#, r#""source":0"#),
        (r#""source":1"#, r#""source":3"#),
        (r#""level":1"#, r#""level":0"#),
        (r#""level":1"#, r#""level":3"#),
        (r#""time":1795943405161"#, r#""time":-1"#),
        (r#""time":1795943405161"#, r#""time":253402207200001"#),
        (r#""time":1795943405161"#, r#""time":18446744073709551615"#),
        (r#""session":1795943400"#, r#""session":"1795943400""#),
        (r#","text":"Connected""#, ""),
        (r#""text":"Connected""#, r#""text":"Connected","later":1"#),
    ] {
        let message = format!(r#"{{"channel":3,"body":{}}}"#, LINE.replace(valid, changed));
        assert!(
            HelperMessage::decode(message.as_bytes()).is_err(),
            "{message}"
        );
    }
}

#[test]
fn what_an_app_may_not_send_is_refused() {
    for bytes in [
        &b"not json"[..],
        br#"{"channel":0,"sequence":1,"kind":1,"body":{}}"#,
        br#"{"channel":4,"sequence":1,"kind":1,"body":{}}"#,
        br#"{"channel":2,"sequence":1,"kind":1,"body":{}}"#,
        br#"{"channel":3,"sequence":1,"kind":1,"body":{}}"#,
        br#"{"channel":2,"kind":1,"body":{}}"#,
        br#"{"channel":3,"body":{}}"#,
        br#"{"channel":1,"kind":1,"body":{}}"#,
        br#"{"channel":1,"sequence":1,"body":{}}"#,
        br#"{"channel":1,"sequence":1,"kind":0,"body":{}}"#,
        br#"{"channel":1,"sequence":1,"kind":13,"body":{}}"#,
        br#"{"channel":1,"sequence":-1,"kind":1,"body":{}}"#,
        br#"{"channel":1,"sequence":1,"kind":"1","body":{}}"#,
        br#"{"channel":1,"sequence":1,"kind":1}"#,
        br#"{"channel":1,"sequence":1,"kind":1,"body":null}"#,
        br#"{"channel":1,"sequence":1,"kind":1,"body":{},"later":1}"#,
    ] {
        assert!(AppMessage::decode(bytes).is_err());
    }
}

#[test]
fn what_the_helper_may_not_send_is_refused() {
    for bytes in [
        &b"not json"[..],
        br#"{"channel":0,"body":{}}"#,
        br#"{"channel":4,"body":{}}"#,
        br#"{"channel":1,"kind":1,"body":{}}"#,
        br#"{"channel":1,"sequence":1,"body":{}}"#,
        br#"{"channel":1,"sequence":1,"kind":13,"body":{}}"#,
        br#"{"channel":2,"body":{}}"#,
        br#"{"channel":2,"kind":0,"body":{}}"#,
        br#"{"channel":2,"kind":4,"body":{}}"#,
        br#"{"channel":2,"sequence":1,"kind":1,"body":{}}"#,
        br#"{"channel":2,"sequence":null,"kind":1,"body":{}}"#,
    ] {
        assert!(HelperMessage::decode(bytes).is_err());
    }
}

#[test]
fn a_message_whose_values_have_no_names_is_refused() {
    for bytes in [
        &b"[1,1,1,{}]"[..],
        br#"{"channel":1,"sequence":1,"kind":1,"body":[]}"#,
    ] {
        assert!(AppMessage::decode(bytes).is_err());
        assert!(HelperMessage::decode(bytes).is_err());
    }
    for bytes in [
        &br#"{"channel":2,"kind":1,"body":[]}"#[..],
        br#"{"channel":2,"kind":2,"body":[]}"#,
        br#"{"channel":2,"kind":3,"body":[]}"#,
        br#"{"channel":3,"body":[1795943405161,1795943400,1,1,"Connected"]}"#,
    ] {
        assert!(HelperMessage::decode(bytes).is_err());
    }
}

#[test]
fn a_body_that_holds_a_field_that_is_not_known_is_refused() {
    for kind in 1..=12 {
        let bytes = format!(r#"{{"channel":1,"sequence":1,"kind":{kind},"body":{{"later":1}}}}"#);
        assert!(
            AppMessage::decode(bytes.as_bytes()).is_err(),
            "request {kind}"
        );
        assert!(
            HelperMessage::decode(bytes.as_bytes()).is_err(),
            "answer {kind}"
        );
    }
    for bytes in [
        &br#"{"channel":2,"kind":1,"body":{"later":1}}"#[..],
        br#"{"channel":2,"kind":2,"body":{"later":1}}"#,
        br#"{"channel":2,"kind":3,"body":{"later":1}}"#,
    ] {
        assert!(HelperMessage::decode(bytes).is_err());
    }
}
