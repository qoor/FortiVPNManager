use std::fmt::Write as _;
use std::io;

use fvm_common_base::protocol::RuleProblem;
use fvm_common_base::validation::{HostProblem, TextProblem};
use fvm_user_protocol::ui::Secret;

use super::*;

fn content(text: &str, loose_mode: Option<u32>) -> FileContent {
    FileContent {
        bytes: text.as_bytes().to_vec(),
        loose_mode,
    }
}

fn reading(text: &str) -> Reading {
    read(Ok(Some(content(text, None))))
}

fn decode(text: &str) -> (FileSettings, Vec<SettingsWarning>) {
    match reading(text) {
        Reading::Good { settings, warnings } => (settings, warnings),
        other => panic!("{text:?} did not read: {other:?}"),
    }
}

fn settings_of(text: &str) -> FileSettings {
    decode(text).0
}

fn warnings_of(text: &str) -> Vec<SettingsWarning> {
    decode(text).1
}

fn load_error(text: &str) -> Option<ContentError> {
    match reading(text) {
        Reading::Good { .. } => None,
        Reading::Bad {
            error: SettingsError::Content(error),
            ..
        } => Some(error),
        other => panic!("{text:?}: {other:?}"),
    }
}

fn error(text: &str) -> ContentError {
    load_error(text).unwrap_or_else(|| panic!("{text:?} read"))
}

fn kind(text: &str) -> ContentErrorKind {
    error(text).kind
}

fn at(line: usize, column: usize) -> Position {
    Position { line, column }
}

fn warning(kind: SettingsWarningKind, line: usize, column: usize) -> SettingsWarning {
    SettingsWarning {
        position: Some(at(line, column)),
        kind,
    }
}

fn unknown(path: &str) -> SettingsWarningKind {
    SettingsWarningKind::UnknownKey {
        path: path.to_owned(),
    }
}

fn row(list: RuleList, index: usize, kind: RowProblemKind) -> ContentErrorKind {
    ContentErrorKind::ExceptionRow {
        list,
        problem: RowProblem { index, kind },
    }
}

fn row_problem(index: usize, kind: RowProblemKind) -> RowProblem {
    RowProblem { index, kind }
}

fn time(hour: u8, minute: u8) -> TimeOfDay {
    TimeOfDay { hour, minute }
}

fn net(text: &str) -> Ipv4Network {
    parse_entry(text).unwrap_or_else(|| panic!("{text} is not an entry"))
}

fn pin(fill: char) -> String {
    format!("pin-sha256:{}=", fill.to_string().repeat(43))
}

fn hosts(count: usize) -> Vec<String> {
    (1..=count)
        .map(|n| format!("10.0.{}.{}", n / 256, n % 256))
        .collect()
}

fn block_list(items: &[String]) -> String {
    items.iter().fold(String::new(), |mut list, item| {
        let _ = writeln!(list, "    - {item}");
        list
    })
}

fn good(settings: FileSettings) -> Reading {
    Reading::Good {
        settings,
        warnings: Vec::new(),
    }
}

fn changed(change: impl FnOnce(&mut FileSettings)) -> FileSettings {
    let mut settings = FileSettings::default();
    change(&mut settings);
    settings
}

fn strings(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|&text| text.to_owned()).collect()
}

/// Settings with every value changed from the defaults.
fn non_default() -> FileSettings {
    let mut settings = FileSettings::default();
    settings.vpn.host = "vpn.example.com".into();
    settings.vpn.port = 8443;
    settings.vpn.username = "bob".into();
    settings.vpn.dtls = true;
    settings.vpn.trusted_cert_pins = vec![pin('A'), pin('E')];
    settings.otp.gmail_address = "otp@example.com".into();
    settings.otp.method = OtpMethod::Imap;
    let connection = &mut settings.connection;
    connection.auto_connect_on_launch = false;
    connection.session_max_minutes = 175;
    connection.proactive_reconnect = false;
    connection.proactive_margin_minutes = 7;
    connection.schedule.enabled = true;
    connection.schedule.days = vec![Weekday::Mon, Weekday::Wed, Weekday::Sat];
    connection.schedule.start = time(8, 30);
    connection.schedule.end = time(19, 5);
    connection.schedule.away_minutes = 90;
    settings.exception_rules.networks = vec![net("10.20.161.0/24")];
    settings.exception_rules.targets = vec![net("10.30.161.16"), net("10.30.170.0/24")];
    settings
}

fn found() -> ExistingClientSettings {
    ExistingClientSettings {
        source: "/home/bob/.config/openfortivpn/config".to_owned(),
        host: Some("vpn.example.com".to_owned()),
        port: 8443,
        username: Some("bob".to_owned()),
        password: Some(Secret::new("secret".to_owned())),
        certificate_pins: vec![pin('I')],
        ignored_keys: strings(&["realm", "set-dns"]),
    }
}

#[test]
fn no_file_holds_the_defaults() {
    assert_eq!(read(Ok(None)), Reading::Absent);
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_without_warnings() {
    for error in [
        FileError::NotRegularFile,
        FileError::DanglingSymlink,
        FileError::Os(OsError {
            code: Some(13),
            text: "Permission denied".to_owned(),
        }),
    ] {
        assert_eq!(
            read(Err(error.clone())),
            Reading::Bad {
                error: SettingsError::File(error),
                warnings: Vec::new(),
            }
        );
    }
}

#[test]
fn loose_permissions_are_the_first_warning_and_stay_with_an_error() {
    let permissions = SettingsWarning {
        position: None,
        kind: SettingsWarningKind::LoosePermissions { mode: 0o644 },
    };
    assert_eq!(
        read(Ok(Some(content("theme: dark\n", Some(0o644))))),
        Reading::Good {
            settings: FileSettings::default(),
            warnings: vec![permissions.clone(), warning(unknown("theme"), 1, 1)],
        }
    );
    assert_eq!(
        read(Ok(Some(content(
            "theme: dark\nvpn:\n  port: 0\n",
            Some(0o644)
        )))),
        Reading::Bad {
            error: SettingsError::Content(ContentError {
                position: at(3, 9),
                kind: ContentErrorKind::OutOfRange {
                    path: "vpn.port".into(),
                    raw: "0".into(),
                    minimum: 1,
                    maximum: 65_535,
                },
            }),
            warnings: vec![permissions.clone()],
        }
    );
    let Reading::Bad { error, warnings } = read(Ok(Some(content("vpn: [\n", Some(0o644))))) else {
        panic!("a syntax error read");
    };
    assert!(matches!(
        error,
        SettingsError::Content(ContentError {
            kind: ContentErrorKind::Syntax { .. },
            ..
        })
    ));
    assert_eq!(warnings, [permissions]);
}

#[test]
fn an_error_carries_no_warnings_about_the_content() {
    let Reading::Bad { error, warnings } = reading("theme: dark\nvpn:\n  port: 0\n") else {
        panic!("a value out of range read");
    };
    assert!(matches!(
        error,
        SettingsError::Content(ContentError {
            kind: ContentErrorKind::OutOfRange { .. },
            ..
        })
    ));
    assert_eq!(warnings, []);
}

#[test]
fn empty_comment_only_and_null_documents_give_the_defaults() {
    for text in [
        "",
        "\n\n",
        "   \n",
        "# only a comment\n# another\n",
        "---\n",
        "---\n...\n",
        "~\n",
        "null\n",
    ] {
        assert_eq!(
            decode(text),
            (FileSettings::default(), Vec::new()),
            "{text:?}"
        );
    }
}

#[test]
fn a_full_document_in_block_style() {
    let text = format!(
        "schema_version: 1
vpn:
  host: vpn.example.com
  port: 8443
  username: bob
  dtls: true
  trusted_cert_pins:
    - {a}
    - \"{e}\"
otp:
  gmail_address: otp@example.com
  method: imap
connection:
  auto_connect_on_launch: false
  session_max_minutes: 175
  proactive_reconnect:
    enabled: false
    margin_minutes: 7
  schedule:
    enabled: true
    days:
      - sat
      - mon
      - wed
    start: \"08:30\"
    end: 19:05
    away_minutes: 90
routes:
  networks:
    - 10.20.161.0/24
  bypass_vpn:
    - 10.30.161.16
    - \"10.30.170.0/24\"",
        a = pin('A'),
        e = pin('E'),
    );
    assert_eq!(decode(&text), (non_default(), Vec::new()));
}

#[test]
fn a_full_document_in_flow_style() {
    let text = format!(
        "{{schema_version: 1, vpn: {{host: vpn.example.com, port: 8443, username: bob,
 dtls: true, trusted_cert_pins: [\"{a}\", '{e}']}},
 otp: {{gmail_address: otp@example.com, method: \"imap\"}},
 connection: {{auto_connect_on_launch: false, session_max_minutes: 175,
 proactive_reconnect: {{enabled: false, margin_minutes: 7}},
 schedule: {{enabled: true, days: [mon, wed, sat, wed], start: 8:30, end: '19:05', away_minutes: 90}}}},
 routes: {{networks: [\"10.20.161.0/24\"], bypass_vpn: [10.30.161.16/32, '10.30.170.0/24']}}}}",
        a = pin('A'),
        e = pin('E'),
    );
    assert_eq!(settings_of(&text), non_default());
}

#[test]
fn missing_keys_keep_the_defaults() {
    assert_eq!(
        decode(
            "vpn:\n  host: gw.example.com\nconnection:\n  proactive_reconnect:\n    margin_minutes: 10"
        ),
        (
            changed(|s| {
                s.vpn.host = "gw.example.com".into();
                s.connection.proactive_margin_minutes = 10;
            }),
            Vec::new()
        )
    );
}

#[test]
fn null_values_and_sections_keep_the_defaults() {
    for text in [
        "vpn:\n",
        "vpn: ~\n",
        "vpn: null\n",
        "vpn:\n  port:\n",
        "vpn:\n  port: ~\n",
        "vpn:\n  host: NULL\n",
        "connection:\n  proactive_reconnect:\n",
        "connection:\n  auto_connect_on_launch: Null\n",
        "schema_version:\n",
        "vpn:\n  trusted_cert_pins:\n",
    ] {
        assert_eq!(settings_of(text), FileSettings::default(), "{text:?}");
    }
}

#[test]
fn string_fields_keep_their_text_as_written() {
    let settings = settings_of(
        "vpn:\n  host: 10.0.0.1\n  username: 0123\notp:\n  gmail_address: '\u{D55C}\u{AE00}@example.com'\n",
    );
    assert_eq!(settings.vpn.host, "10.0.0.1");
    assert_eq!(settings.vpn.username, "0123");
    assert_eq!(settings.otp.gmail_address, "\u{D55C}\u{AE00}@example.com");
    assert_eq!(
        settings_of("vpn:\n  username: \"\u{C601}\u{C5C5}\u{BD80} \u{1F680} \\u00A0x\"\n")
            .vpn
            .username,
        "\u{C601}\u{C5C5}\u{BD80} \u{1F680} \u{A0}x"
    );
    assert_eq!(settings_of("vpn:\n  host: \"\"\n").vpn.host, "");
}

#[test]
fn a_leading_bom_and_crlf_line_ends() {
    let settings = settings_of("\u{FEFF}vpn:\r\n  host: gw\r\n  port: 8443\r\n");
    assert_eq!(settings.vpn.host, "gw");
    assert_eq!(settings.vpn.port, 8443);
    assert_eq!(error("\u{FEFF}vpn:\n  port: 0443\n").position, at(2, 9));
    assert_eq!(
        error("vpn:\r\n  host: gw\r\n  port: 0443\r\n").position,
        at(3, 9)
    );
}

#[test]
fn unknown_keys_become_warnings_with_positions() {
    let (settings, warnings) = decode(
        "schema_version: 1\ntheme: dark\nvpn:\n  host: gw\n  insecure-cert: 1\nconnection:\n  proactive_reconnect: { enabled: true, jitter: 3 }",
    );
    assert_eq!(settings.vpn.host, "gw");
    assert_eq!(
        warnings,
        [
            warning(unknown("theme"), 2, 1),
            warning(unknown("vpn.insecure-cert"), 5, 3),
            warning(unknown("connection.proactive_reconnect.jitter"), 7, 41),
        ]
    );
}

#[test]
fn values_of_unknown_keys_are_not_type_checked() {
    assert_eq!(
        decode("future:\n  port: \"443\"\n  list: [1, 2]\n"),
        (
            FileSettings::default(),
            vec![warning(unknown("future"), 1, 1)]
        )
    );
}

#[test]
fn the_old_keys_are_unknown_keys() {
    let text = format!(
        "vpn:\n  client: openfortivpn\n  realm: corp\n  trusted_certs:\n    - {digest}\n  trusted_cert_pins:\n    - {a}\notp:\n  google_client_id: 123-abc.apps.googleusercontent.com\nconnection:\n  reconnect_after_sleep: {{ enabled: yes, min_sleep_minutes: 0 }}\n",
        digest = "a".repeat(64),
        a = pin('A'),
    );
    assert_eq!(
        decode(&text),
        (
            changed(|s| s.vpn.trusted_cert_pins = vec![pin('A')]),
            vec![
                warning(unknown("vpn.client"), 2, 3),
                warning(unknown("vpn.realm"), 3, 3),
                warning(unknown("vpn.trusted_certs"), 4, 3),
                warning(unknown("otp.google_client_id"), 9, 3),
                warning(unknown("connection.reconnect_after_sleep"), 11, 3),
            ]
        )
    );
}

#[test]
fn string_fields_refuse_control_separator_bom_and_noncharacter_code_points() {
    for (text, path, scalar) in [
        ("vpn:\n  host: \"a\\tb\"\n", "vpn.host", 0x09),
        ("vpn:\n  host: \"a\\x01b\"\n", "vpn.host", 0x01),
        ("vpn:\n  username: \"a\\nb\"\n", "vpn.username", 0x0A),
        ("vpn:\n  username: \"a\\Nb\"\n", "vpn.username", 0x85),
        ("vpn:\n  username: \"a\\x9Fb\"\n", "vpn.username", 0x9F),
        ("vpn:\n  username: \"a\\Lb\"\n", "vpn.username", 0x2028),
        ("vpn:\n  username: \"a\\Pb\"\n", "vpn.username", 0x2029),
        (
            "otp:\n  gmail_address: \"a\\uFEFFb\"\n",
            "otp.gmail_address",
            0xFEFF,
        ),
        (
            "otp:\n  gmail_address: \"\\uFDD0\"\n",
            "otp.gmail_address",
            0xFDD0,
        ),
        (
            "otp:\n  gmail_address: \"\\uFFFF\"\n",
            "otp.gmail_address",
            0xFFFF,
        ),
        (
            "otp:\n  gmail_address: \"\\U0001FFFE\"\n",
            "otp.gmail_address",
            0x1FFFE,
        ),
        ("vpn:\n  host: \"a\u{FEFF}b\"\n", "vpn.host", 0xFEFF),
        ("vpn:\n  host: \"a\tb\"\n", "vpn.host", 0x09),
        ("vpn:\n  host: |\n    gw\n", "vpn.host", 0x0A),
    ] {
        let error = error(text);
        assert_eq!(
            error.kind,
            ContentErrorKind::InvalidCharacter {
                path: path.into(),
                scalar
            },
            "{text:?}"
        );
        assert!(matches!(error.position.line, 2 | 3), "{text:?}");
    }
}

#[test]
fn a_host_that_is_not_a_host_name_or_an_ipv4_address_is_an_error_at_the_value() {
    for (host, problem) in [
        ("a_b".to_owned(), HostProblem::NotHostNameOrIpv4Address),
        (
            "https://vpn.example.com".to_owned(),
            HostProblem::NotHostNameOrIpv4Address,
        ),
        ("10.0.0".to_owned(), HostProblem::NotHostNameOrIpv4Address),
        ("a".repeat(254), HostProblem::TooLong),
    ] {
        assert_eq!(
            error(&format!("vpn:\n  host: {host}\n")),
            ContentError {
                position: at(2, 9),
                kind: ContentErrorKind::InvalidHost {
                    path: "vpn.host".into(),
                    problem,
                },
            },
            "{host}"
        );
    }
}

#[test]
fn a_missing_version_means_one() {
    assert_eq!(settings_of("vpn: {}\n"), FileSettings::default());
    assert_eq!(settings_of("schema_version: 1\n"), FileSettings::default());
}

#[test]
fn a_newer_version_is_refused() {
    assert_eq!(
        error("schema_version: 2\n"),
        ContentError {
            position: at(1, 17),
            kind: ContentErrorKind::NewerSchemaVersion { version: 2 },
        }
    );
}

#[test]
fn a_newer_version_wins_over_everything_else() {
    assert_eq!(
        kind(
            "vpn:\n  port: 0443\n  trusted_cert_pins: { primary: x }\nschema_version: 3\nconnection:\n  session_max_minutes: \"forever\"\n  x: !!int 1\n"
        ),
        ContentErrorKind::NewerSchemaVersion { version: 3 }
    );
}

#[test]
fn invalid_versions() {
    for (text, expected) in [
        ("schema_version: 0\n", "out"),
        ("schema_version: 99999999999999999999999\n", "out"),
        ("schema_version: \"1\"\n", "quoted"),
        ("schema_version: 01\n", "invalid"),
        ("schema_version: v1\n", "invalid"),
    ] {
        let error = error(text);
        assert_eq!(error.position, at(1, 17), "{text:?}");
        let matched = match (&error.kind, expected) {
            (
                ContentErrorKind::OutOfRange {
                    path,
                    minimum: 1,
                    maximum: 1,
                    ..
                },
                "out",
            )
            | (ContentErrorKind::InvalidInteger { path, .. }, "invalid") => {
                path == "schema_version"
            }
            (ContentErrorKind::QuotedNumber { path, raw }, "quoted") => {
                path == "schema_version" && raw == "1"
            }
            _ => false,
        };
        assert!(matched, "{text:?}: {:?}", error.kind);
    }
}

#[test]
fn invalid_certificate_pins_are_dropped_with_warnings() {
    let text = format!(
        "vpn:\n  trusted_cert_pins:\n    - {a}\n    - not-a-pin\n    - pin-sha256:{short}=\n    - pin-sha256:{long}=\n    - \"{e} \"\n    - ~\n    - {{ sha: \"{i}\" }}\n    - [\"{i}\"]\n    - {i}\n    - \"{a}\"\n    - \u{FF10}{i}\n",
        a = pin('A'),
        short = "A".repeat(42),
        long = "A".repeat(44),
        e = pin('E'),
        i = pin('I'),
    );
    let invalid = |index| SettingsWarningKind::InvalidCertificatePin { index };
    assert_eq!(
        decode(&text),
        (
            changed(|s| s.vpn.trusted_cert_pins = vec![pin('A'), pin('I')]),
            vec![
                warning(invalid(1), 4, 7),
                warning(invalid(2), 5, 7),
                warning(invalid(3), 6, 7),
                warning(invalid(4), 7, 7),
                warning(invalid(5), 8, 7),
                warning(invalid(6), 9, 7),
                warning(invalid(7), 10, 7),
                warning(
                    SettingsWarningKind::DuplicateCertificatePin { index: 9 },
                    12,
                    7
                ),
                warning(invalid(10), 13, 7),
            ]
        )
    );
}

#[test]
fn pins_past_the_limit_are_dropped_with_one_warning() {
    let pins: Vec<String> = ['A', 'E', 'I', 'M', 'Q', 'U'].map(pin).to_vec();
    let items = block_list(&[&pins[..4], &pins[..1], &pins[4..]].concat());
    assert_eq!(
        decode(&format!("vpn:\n  trusted_cert_pins:\n{items}")),
        (
            changed(|s| s.vpn.trusted_cert_pins = pins[..4].to_vec()),
            vec![
                warning(
                    SettingsWarningKind::DuplicateCertificatePin { index: 4 },
                    7,
                    7
                ),
                warning(
                    SettingsWarningKind::TooManyCertificatePins { limit: 4 },
                    8,
                    7
                ),
            ]
        )
    );
    let items = block_list(&pins[..5]);
    assert_eq!(
        warnings_of(&format!("vpn:\n  trusted_cert_pins:\n{items}")),
        [warning(
            SettingsWarningKind::TooManyCertificatePins { limit: 4 },
            7,
            7
        )]
    );
}

#[test]
fn empty_certificate_pin_lists() {
    for text in [
        "vpn:\n  trusted_cert_pins: []\n",
        "vpn:\n  trusted_cert_pins:\n",
    ] {
        assert_eq!(
            decode(text),
            (FileSettings::default(), Vec::new()),
            "{text:?}"
        );
    }
}

#[test]
fn integers_must_be_canonical() {
    for raw in [
        "0443",
        "2:30",
        "0x1BB",
        "0X1bb",
        "1_0",
        "+443",
        "-1",
        "443.0",
        "1e3",
        "0o12",
        "0b1",
        "00",
        "abc",
        "1 2",
        ".inf",
        "\u{FF14}\u{FF14}\u{FF13}",
    ] {
        assert_eq!(
            error(&format!("vpn:\n  port: {raw}\n")),
            ContentError {
                position: at(2, 9),
                kind: ContentErrorKind::InvalidInteger {
                    path: "vpn.port".into(),
                    raw: raw.into()
                },
            },
            "{raw}"
        );
    }
}

#[test]
fn every_integer_field_uses_the_strict_rule() {
    for (text, path, position) in [
        ("schema_version: 0443\n", "schema_version", at(1, 17)),
        (
            "connection:\n  session_max_minutes: 2:30\n",
            "connection.session_max_minutes",
            at(2, 24),
        ),
        (
            "connection:\n  proactive_reconnect: { enabled: true, margin_minutes: 0x1BB }\n",
            "connection.proactive_reconnect.margin_minutes",
            at(2, 57),
        ),
        (
            "connection:\n  schedule:\n    away_minutes: 1_0\n",
            "connection.schedule.away_minutes",
            at(3, 19),
        ),
    ] {
        let error = error(text);
        assert!(
            matches!(&error.kind, ContentErrorKind::InvalidInteger { path: error_path, .. } if error_path == path),
            "{text:?}: {:?}",
            error.kind
        );
        assert_eq!(error.position, position, "{text:?}");
    }
}

#[test]
fn quoted_numbers_have_their_own_problem() {
    for literal in ["\"443\"", "'443'", "\"0x1BB\"", "\" 8443 \"", "'-1'"] {
        let error = error(&format!("vpn:\n  port: {literal}\n"));
        assert!(
            matches!(&error.kind, ContentErrorKind::QuotedNumber { path, .. } if path == "vpn.port"),
            "{literal}: {:?}",
            error.kind
        );
        assert_eq!(error.position, at(2, 9));
    }
}

#[test]
fn a_quoted_non_number_is_a_type_mismatch() {
    assert_eq!(
        error("vpn:\n  port: \"https\"\n"),
        ContentError {
            position: at(2, 9),
            kind: ContentErrorKind::TypeMismatch {
                path: "vpn.port".into(),
                expected: ValueKind::Integer
            },
        }
    );
}

#[test]
fn booleans_take_the_yaml_1_2_core_spellings() {
    for (raw, value) in [
        ("true", true),
        ("True", true),
        ("TRUE", true),
        ("false", false),
        ("False", false),
        ("FALSE", false),
    ] {
        let settings = settings_of(&format!("connection:\n  auto_connect_on_launch: {raw}\n"));
        assert_eq!(settings.connection.auto_connect_on_launch, value, "{raw}");
    }
}

#[test]
fn quoted_booleans_have_their_own_problem() {
    for literal in ["\"true\"", "'false'", "\"yes\"", "'Off'"] {
        let error = error(&format!(
            "connection:\n  auto_connect_on_launch: {literal}\n"
        ));
        assert!(
            matches!(&error.kind, ContentErrorKind::QuotedBoolean { path, .. } if path == "connection.auto_connect_on_launch"),
            "{literal}: {:?}",
            error.kind
        );
        assert_eq!(error.position, at(2, 27));
    }
}

#[test]
fn a_quoted_non_boolean_is_a_type_mismatch() {
    assert_eq!(
        kind("connection:\n  auto_connect_on_launch: \"maybe\"\n"),
        ContentErrorKind::TypeMismatch {
            path: "connection.auto_connect_on_launch".into(),
            expected: ValueKind::Boolean
        }
    );
}

#[test]
fn yaml_1_1_booleans_and_numbers_are_not_booleans() {
    for raw in ["yes", "no", "on", "off", "y", "n", "1", "0"] {
        assert_eq!(
            error(&format!(
                "connection:\n  proactive_reconnect: {{ enabled: {raw} }}\n"
            )),
            ContentError {
                position: at(2, 35),
                kind: ContentErrorKind::InvalidBoolean {
                    path: "connection.proactive_reconnect.enabled".into(),
                    raw: raw.into()
                },
            }
        );
    }
}

#[test]
fn dtls_is_off_unless_the_file_turns_it_on() {
    for (text, expected) in [
        ("vpn:\n  host: vpn.example.com\n", false),
        ("vpn:\n  dtls: true\n", true),
        ("vpn:\n  dtls: false\n", false),
        ("vpn:\n  dtls: ~\n", false),
    ] {
        let (settings, warnings) = decode(text);
        assert_eq!(settings.vpn.dtls, expected, "{text:?}");
        assert!(warnings.is_empty(), "{text:?}");
    }
}

#[test]
fn a_dtls_value_that_is_not_a_boolean_is_an_error_at_the_value() {
    let path = || "vpn.dtls".to_owned();
    for (raw, expected) in [
        (
            "yes",
            ContentErrorKind::InvalidBoolean {
                path: path(),
                raw: "yes".into(),
            },
        ),
        (
            "1",
            ContentErrorKind::InvalidBoolean {
                path: path(),
                raw: "1".into(),
            },
        ),
        (
            "\"false\"",
            ContentErrorKind::QuotedBoolean {
                path: path(),
                raw: "false".into(),
            },
        ),
        (
            "[true]",
            ContentErrorKind::TypeMismatch {
                path: path(),
                expected: ValueKind::Boolean,
            },
        ),
    ] {
        assert_eq!(
            error(&format!("vpn:\n  host: vpn.example.com\n  dtls: {raw}\n")),
            ContentError {
                position: at(3, 9),
                kind: expected,
            },
            "{raw}"
        );
    }
}

fn range_cases() -> Vec<(&'static str, &'static str, bool)> {
    vec![
        ("vpn:\n  port: 0\n", "vpn.port", false),
        ("vpn:\n  port: 1\n", "vpn.port", true),
        ("vpn:\n  port: 65535\n", "vpn.port", true),
        ("vpn:\n  port: 65536\n", "vpn.port", false),
        ("vpn:\n  port: 99999999999999999999999\n", "vpn.port", false),
        (
            "connection:\n  session_max_minutes: 9\n",
            "connection.session_max_minutes",
            false,
        ),
        (
            "connection:\n  session_max_minutes: 10\n",
            "connection.session_max_minutes",
            true,
        ),
        (
            "connection:\n  session_max_minutes: 1440\n",
            "connection.session_max_minutes",
            true,
        ),
        (
            "connection:\n  session_max_minutes: 1441\n",
            "connection.session_max_minutes",
            false,
        ),
        (
            "connection:\n  proactive_reconnect: { margin_minutes: 0 }\n",
            "connection.proactive_reconnect.margin_minutes",
            false,
        ),
        (
            "connection:\n  proactive_reconnect: { margin_minutes: 1 }\n",
            "connection.proactive_reconnect.margin_minutes",
            true,
        ),
        (
            "connection:\n  proactive_reconnect: { margin_minutes: 60 }\n",
            "connection.proactive_reconnect.margin_minutes",
            true,
        ),
        (
            "connection:\n  proactive_reconnect: { margin_minutes: 61 }\n",
            "connection.proactive_reconnect.margin_minutes",
            false,
        ),
        (
            "connection:\n  schedule: { away_minutes: 0 }\n",
            "connection.schedule.away_minutes",
            false,
        ),
        (
            "connection:\n  schedule: { away_minutes: 1 }\n",
            "connection.schedule.away_minutes",
            true,
        ),
        (
            "connection:\n  schedule: { away_minutes: 1440 }\n",
            "connection.schedule.away_minutes",
            true,
        ),
        (
            "connection:\n  schedule: { away_minutes: 1441 }\n",
            "connection.schedule.away_minutes",
            false,
        ),
    ]
}

#[test]
fn range_limits() {
    for (text, path, valid) in range_cases() {
        let error = load_error(text);
        if valid {
            assert_eq!(error, None, "{text:?}");
        } else {
            let error = error.unwrap_or_else(|| panic!("{text:?} read"));
            assert!(
                matches!(&error.kind, ContentErrorKind::OutOfRange { path: error_path, .. } if error_path == path),
                "{text:?}: {:?}",
                error.kind
            );
            assert_eq!(error.position.line, text.lines().count());
        }
    }
}

#[test]
fn the_margin_must_be_less_than_the_session() {
    assert_eq!(
        error(
            "connection:\n  session_max_minutes: 30\n  proactive_reconnect: { enabled: true, margin_minutes: 30 }",
        ),
        ContentError {
            position: at(3, 57),
            kind: ContentErrorKind::MarginNotLessThanSession {
                margin: 30,
                session: 30
            },
        }
    );
    assert_eq!(
        kind(
            "connection:\n  proactive_reconnect: { margin_minutes: 45 }\n  session_max_minutes: 30\n"
        ),
        ContentErrorKind::MarginNotLessThanSession {
            margin: 45,
            session: 30
        }
    );
    assert_eq!(load_error("connection:\n  session_max_minutes: 10\n"), None);
    assert_eq!(
        load_error(
            "connection:\n  session_max_minutes: 10\n  proactive_reconnect: { margin_minutes: 9 }\n"
        ),
        None
    );
}

#[test]
fn accepted_otp_methods() {
    for (raw, expected) in [
        ("imap", OtpMethod::Imap),
        ("\"imap\"", OtpMethod::Imap),
        ("gmail_api", OtpMethod::GmailApi),
        ("'gmail_api'", OtpMethod::GmailApi),
        ("~", OtpMethod::GmailApi),
        ("", OtpMethod::GmailApi),
    ] {
        let (settings, warnings) = decode(&format!("otp:\n  method: {raw}\n"));
        assert_eq!(settings.otp.method, expected, "{raw}");
        assert_eq!(warnings, []);
    }
}

#[test]
fn other_otp_methods_are_errors_at_the_value() {
    for raw in [
        "IMAP",
        "Gmail_API",
        "gmail-api",
        "pop3",
        "\"\"",
        "true",
        "1",
    ] {
        let text = if raw == "\"\"" { "" } else { raw };
        assert_eq!(
            error(&format!(
                "otp:\n  gmail_address: a@example.com\n  method: {raw}\n"
            )),
            ContentError {
                position: at(3, 11),
                kind: ContentErrorKind::InvalidChoice {
                    path: "otp.method".into(),
                    raw: text.into(),
                    allowed: vec!["imap".into(), "gmail_api".into()],
                },
            },
            "{raw}"
        );
    }
}

#[test]
fn missing_otp_keys_keep_the_defaults() {
    let otp = settings_of("otp:\n  gmail_address: a@example.com\n").otp;
    assert_eq!(otp.gmail_address, "a@example.com");
    assert_eq!(otp.method, OtpMethod::GmailApi);
}

#[test]
fn anchors_and_aliases_are_refused_at_the_anchor() {
    for (text, position) in [
        ("vpn: &v\n  host: a\n".to_owned(), at(1, 6)),
        ("base: &p 8443\nvpn:\n  port: *p\n".to_owned(), at(1, 7)),
        ("vpn:\n  host: &h gw\n  username: *h\n".to_owned(), at(2, 9)),
        (
            format!("vpn:\n  trusted_cert_pins: [&d {}]\n", "a".repeat(64)),
            at(2, 23),
        ),
        ("&root\nvpn: {}\n".to_owned(), at(1, 1)),
        ("&root [a]\n".to_owned(), at(1, 1)),
        ("schema_version: &v 1\n".to_owned(), at(1, 17)),
    ] {
        assert_eq!(
            error(&text),
            ContentError {
                position,
                kind: ContentErrorKind::AnchorOrAlias,
            },
            "{text:?}"
        );
    }
}

#[test]
fn merge_keys_are_refused() {
    for (text, position) in [
        ("vpn:\n  <<: { port: 8443 }\n", at(2, 3)),
        (
            "defaults: { port: 8443 }\nvpn:\n  host: gw\n  <<: {}\n",
            at(4, 3),
        ),
        ("<<: { vpn: {} }\n", at(1, 1)),
    ] {
        assert_eq!(
            error(text),
            ContentError {
                position,
                kind: ContentErrorKind::MergeKey,
            },
            "{text:?}"
        );
    }
}

#[test]
fn a_quoted_merge_lookalike_is_just_an_unknown_key() {
    assert_eq!(
        warnings_of("vpn:\n  \"<<\": 1\n"),
        [warning(unknown("vpn.<<"), 2, 3)]
    );
}

#[test]
fn explicit_tags_are_refused() {
    for (text, tag, position) in [
        (
            "vpn:\n  port: !!int 443\n",
            "tag:yaml.org,2002:int",
            at(2, 9),
        ),
        (
            "vpn:\n  host: !!str gw\n",
            "tag:yaml.org,2002:str",
            at(2, 9),
        ),
        ("vpn:\n  host: !custom gw\n", "!custom", at(2, 9)),
        (
            "vpn: !!map\n  host: gw\n",
            "tag:yaml.org,2002:map",
            at(1, 6),
        ),
        (
            "vpn:\n  trusted_cert_pins: !!seq []\n",
            "tag:yaml.org,2002:seq",
            at(2, 22),
        ),
        (
            "vpn:\n  port: !!int \"443\"\n",
            "tag:yaml.org,2002:int",
            at(2, 9),
        ),
        (
            "schema_version: !!int 1\n",
            "tag:yaml.org,2002:int",
            at(1, 17),
        ),
        ("future: !!str x\n", "tag:yaml.org,2002:str", at(1, 9)),
    ] {
        assert_eq!(
            error(text),
            ContentError {
                position,
                kind: ContentErrorKind::ExplicitTag { tag: tag.into() },
            },
            "{text:?}"
        );
    }
}

#[test]
fn the_root_must_be_a_mapping() {
    for (text, position) in [
        ("- a\n- b\n", at(1, 1)),
        ("just a string\n", at(1, 1)),
        ("42\n", at(1, 1)),
        ("[]\n", at(1, 1)),
        ("\n\n\"quoted\"\n", at(3, 1)),
    ] {
        assert_eq!(
            error(text),
            ContentError {
                position,
                kind: ContentErrorKind::RootNotMapping,
            },
            "{text:?}"
        );
    }
}

#[test]
fn wrong_node_kinds() {
    let digest = "a".repeat(64);
    for (text, path, expected, position) in [
        ("vpn: 5\n".to_owned(), "vpn", ValueKind::Mapping, at(1, 6)),
        ("vpn: []\n".to_owned(), "vpn", ValueKind::Mapping, at(1, 6)),
        (
            "connection:\n  proactive_reconnect: on\n".to_owned(),
            "connection.proactive_reconnect",
            ValueKind::Mapping,
            at(2, 24),
        ),
        (
            "vpn:\n  host: [a]\n".to_owned(),
            "vpn.host",
            ValueKind::String,
            at(2, 9),
        ),
        (
            "otp:\n  gmail_address: { a: b }\n".to_owned(),
            "otp.gmail_address",
            ValueKind::String,
            at(2, 18),
        ),
        (
            "otp:\n  method: [imap]\n".to_owned(),
            "otp.method",
            ValueKind::String,
            at(2, 11),
        ),
        (
            "vpn:\n  port: { a: 1 }\n".to_owned(),
            "vpn.port",
            ValueKind::Integer,
            at(2, 9),
        ),
        (
            "vpn:\n  port: |\n    443\n".to_owned(),
            "vpn.port",
            ValueKind::Integer,
            at(3, 5),
        ),
        (
            "connection:\n  auto_connect_on_launch: [true]\n".to_owned(),
            "connection.auto_connect_on_launch",
            ValueKind::Boolean,
            at(2, 27),
        ),
        (
            format!("vpn:\n  trusted_cert_pins: {digest}\n"),
            "vpn.trusted_cert_pins",
            ValueKind::Sequence,
            at(2, 22),
        ),
        (
            "vpn:\n  trusted_cert_pins: { a: b }\n".to_owned(),
            "vpn.trusted_cert_pins",
            ValueKind::Sequence,
            at(2, 22),
        ),
        (
            "schema_version: [1]\n".to_owned(),
            "schema_version",
            ValueKind::Integer,
            at(1, 17),
        ),
    ] {
        assert_eq!(
            error(&text),
            ContentError {
                position,
                kind: ContentErrorKind::TypeMismatch {
                    path: path.into(),
                    expected
                },
            },
            "{text:?}"
        );
    }
}

#[test]
fn complex_keys_are_refused() {
    assert_eq!(
        error("vpn:\n  ? [a, b]\n  : c\n"),
        ContentError {
            position: at(2, 5),
            kind: ContentErrorKind::ComplexKey,
        }
    );
}

#[test]
fn deep_nesting_under_an_unknown_key_reads() {
    assert_eq!(
        warnings_of(&format!("notes:\n{}x\n", "- ".repeat(1_200))),
        [warning(unknown("notes"), 1, 1)]
    );
}

#[test]
fn the_default_lists_are_empty() {
    for text in ["routes:\n", "routes: { bypass_vpn: ~, networks: [] }\n"] {
        assert_eq!(
            settings_of(text).exception_rules,
            FileSettings::default().exception_rules,
            "{text:?}"
        );
    }
}

#[test]
fn entries_are_read_and_repeats_dropped_with_a_warning() {
    assert_eq!(
        decode(
            "routes:\n  bypass_vpn:\n    - 10.30.161.16/32\n    - '10.30.170.0/24'\n    - \"10.30.161.16\""
        ),
        (
            changed(|s| {
                s.exception_rules.targets = vec![net("10.30.161.16"), net("10.30.170.0/24")];
            }),
            vec![warning(
                SettingsWarningKind::DuplicateExceptionRow {
                    list: RuleList::Targets,
                    index: 2
                },
                5,
                7
            )]
        )
    );
}

#[test]
fn networks_are_read_like_targets() {
    let (settings, warnings) = decode(
        "routes:\n  networks: [10.20.161.0/24, \"10.30.161.0/24\", 10.20.161.0/24]\n  bypass_vpn: [10.30.161.16]",
    );
    assert_eq!(
        settings.exception_rules.networks,
        [net("10.20.161.0/24"), net("10.30.161.0/24")]
    );
    assert_eq!(
        warnings,
        [warning(
            SettingsWarningKind::DuplicateExceptionRow {
                list: RuleList::Networks,
                index: 2
            },
            2,
            48
        )]
    );
}

#[test]
fn a_malformed_entry_fails_the_file_at_the_entry() {
    assert_eq!(
        error("routes:\n  bypass_vpn:\n    - 10.30.161.16\n    - 10.30.161\n"),
        ContentError {
            position: at(4, 7),
            kind: row(RuleList::Targets, 1, RowProblemKind::Malformed),
        }
    );
    for raw in [
        "10.0.0.1/33",
        "10.0.0.1/032",
        "10.0.0.1/",
        "010.0.0.1",
        "\" 10.0.0.1\"",
        "10.0.0.1/24/8",
        "~",
    ] {
        assert_eq!(
            kind(&format!("routes:\n  networks: [{raw}]\n")),
            row(RuleList::Networks, 0, RowProblemKind::Malformed),
            "{raw}"
        );
    }
}

#[test]
fn wrong_list_shapes() {
    assert_eq!(
        kind("routes: { bypass_vpn: 10.0.0.1 }\n"),
        ContentErrorKind::TypeMismatch {
            path: "routes.bypass_vpn".into(),
            expected: ValueKind::Sequence
        }
    );
    assert_eq!(
        kind("routes: { bypass_vpn: [[10.0.0.1]] }\n"),
        ContentErrorKind::TypeMismatch {
            path: "routes.bypass_vpn".into(),
            expected: ValueKind::String
        }
    );
    assert_eq!(
        warnings_of("routes: { bypass: [] }\n"),
        [warning(unknown("routes.bypass"), 1, 11)]
    );
}

#[test]
fn an_entry_the_common_check_refuses_fails_the_file_at_the_entry() {
    for (text, expected, position) in [
        (
            "routes:\n  networks: [10.0.0.0/7]\n",
            row(
                RuleList::Networks,
                0,
                RowProblemKind::Rule(RuleProblem::PrefixTooShort),
            ),
            at(2, 14),
        ),
        (
            "routes:\n  bypass_vpn:\n    - 10.30.161.16\n    - 127.0.0.1\n",
            row(
                RuleList::Targets,
                1,
                RowProblemKind::Rule(RuleProblem::Unroutable),
            ),
            at(4, 7),
        ),
        (
            "routes:\n  networks: [10.20.161.5/24]\n",
            row(
                RuleList::Networks,
                0,
                RowProblemKind::Rule(RuleProblem::HostBitsSet),
            ),
            at(2, 14),
        ),
        (
            "routes:\n  bypass_vpn:\n    - 10.30.161.0/24\n    - 10.30.161.16\n",
            row(
                RuleList::Targets,
                1,
                RowProblemKind::Rule(RuleProblem::Overlapping),
            ),
            at(4, 7),
        ),
        (
            "routes:\n  networks: [10.20.161.0/24, 10.20.0.0/16]\n",
            row(
                RuleList::Networks,
                1,
                RowProblemKind::Rule(RuleProblem::Overlapping),
            ),
            at(2, 30),
        ),
    ] {
        assert_eq!(
            error(text),
            ContentError {
                position,
                kind: expected,
            },
            "{text:?}"
        );
    }
}

#[test]
fn the_place_of_a_refused_entry_counts_the_repeats_dropped() {
    assert_eq!(
        error(
            "routes:\n  bypass_vpn:\n    - 10.30.161.16\n    - 10.30.161.16\n    - 10.30.161.0/24\n"
        ),
        ContentError {
            position: at(5, 7),
            kind: row(
                RuleList::Targets,
                2,
                RowProblemKind::Rule(RuleProblem::Overlapping)
            ),
        }
    );
}

#[test]
fn the_two_lists_may_overlap_each_other() {
    assert_eq!(
        load_error("routes:\n  networks: [10.30.161.0/24]\n  bypass_vpn: [10.30.161.16]\n"),
        None
    );
}

#[test]
fn at_most_a_hundred_entries() {
    let entries = hosts(101);
    assert_eq!(
        error(&format!("routes:\n  bypass_vpn:\n{}", block_list(&entries))),
        ContentError {
            position: at(103, 7),
            kind: row(
                RuleList::Targets,
                100,
                RowProblemKind::Rule(RuleProblem::TooMany)
            ),
        }
    );
    assert_eq!(
        load_error(&format!(
            "routes:\n  bypass_vpn:\n{}",
            block_list(&entries[..100])
        )),
        None
    );
}

#[test]
fn the_vpn_servers_address_is_no_exception_target() {
    assert_eq!(
        error(
            "vpn:\n  host: \"10.30.161.16\"\nroutes:\n  bypass_vpn:\n    - 10.30.170.0/24\n    - 10.30.170.0/24\n    - 10.30.161.16\n",
        ),
        ContentError {
            position: at(7, 7),
            kind: row(RuleList::Targets, 2, RowProblemKind::VpnServerAddress),
        }
    );
    assert_eq!(
        error("routes:\n  bypass_vpn: [10.30.161.16]\nvpn:\n  host: 10.30.161.16\n").position,
        at(2, 16)
    );
    let named =
        settings_of("vpn:\n  host: \"vpn.example.com\"\nroutes:\n  bypass_vpn: [10.30.161.16]\n");
    assert_eq!(named.exception_rules.targets, [net("10.30.161.16")]);
    let inside =
        settings_of("vpn:\n  host: \"10.30.161.16\"\nroutes:\n  bypass_vpn: [10.30.161.0/24]\n");
    assert_eq!(inside.exception_rules.targets, [net("10.30.161.0/24")]);
    let network =
        settings_of("vpn:\n  host: \"10.30.161.16\"\nroutes:\n  networks: [10.30.161.16]\n");
    assert_eq!(network.exception_rules.networks, [net("10.30.161.16")]);
}

#[test]
fn times_are_text_in_h_mm_or_hh_mm_quoted_or_plain() {
    for (raw, expected) in [
        ("\"09:00\"", time(9, 0)),
        ("'9:00'", time(9, 0)),
        ("9:05", time(9, 5)),
        ("18:00", time(18, 0)),
        ("0:00", time(0, 0)),
        ("\"23:58\"", time(23, 58)),
    ] {
        let schedule = settings_of(&format!(
            "connection:\n  schedule: {{ start: {raw}, end: 23:59 }}\n"
        ))
        .connection
        .schedule;
        assert_eq!(schedule.start, expected, "{raw}");
        assert_eq!(schedule.end, time(23, 59));
    }
}

#[test]
fn other_time_spellings_are_errors_at_the_value() {
    for raw in [
        "\"24:00\"",
        "\"9:60\"",
        "\"09:0\"",
        "\"0900\"",
        "\"9am\"",
        "\"\"",
        "\" 9:00\"",
        "\"09:00:00\"",
        "\"-1:00\"",
        "\"\u{FF19}:00\"",
    ] {
        let error = error(&format!("connection:\n  schedule:\n    start: {raw}\n"));
        assert!(
            matches!(&error.kind, ContentErrorKind::InvalidTime { path, .. } if path == "connection.schedule.start"),
            "{raw}: {:?}",
            error.kind
        );
        assert_eq!(error.position, at(3, 12), "{raw}");
    }
}

#[test]
fn numbers_are_not_times() {
    assert_eq!(
        kind("connection:\n  schedule: { end: 1080 }\n"),
        ContentErrorKind::InvalidTime {
            path: "connection.schedule.end".into(),
            raw: "1080".into()
        }
    );
}

#[test]
fn the_end_must_be_later_than_the_start() {
    assert_eq!(
        error("connection:\n  schedule: { start: \"18:00\", end: \"09:00\" }"),
        ContentError {
            position: at(2, 36),
            kind: ContentErrorKind::ScheduleEndNotAfterStart {
                start: time(18, 0),
                end: time(9, 0)
            },
        }
    );
    assert_eq!(
        error("connection:\n  schedule: { start: \"18:00\" }\n"),
        ContentError {
            position: at(2, 22),
            kind: ContentErrorKind::ScheduleEndNotAfterStart {
                start: time(18, 0),
                end: time(18, 0)
            },
        }
    );
    assert_eq!(
        load_error("connection:\n  schedule: { end: \"09:01\" }\n"),
        None
    );
}

#[test]
fn days_are_normalized() {
    let days = |text: &str| settings_of(text).connection.schedule.days;
    assert_eq!(
        days("connection:\n  schedule: { days: [sun, fri, mon, \"fri\"] }\n"),
        [Weekday::Mon, Weekday::Fri, Weekday::Sun]
    );
    assert_eq!(days("connection:\n  schedule: { days: [] }\n"), []);
    assert_eq!(
        days("connection:\n  schedule: { days: ~ }\n"),
        FileSettings::default().connection.schedule.days
    );
}

#[test]
fn unknown_day_names_are_errors_at_the_item() {
    for raw in ["Mon", "monday", "1", "~", "true"] {
        let error = error(&format!(
            "connection:\n  schedule: {{ days: [mon, {raw}] }}\n"
        ));
        let ContentErrorKind::InvalidChoice { path, allowed, .. } = &error.kind else {
            panic!("{raw}: expected an invalid choice, got {:?}", error.kind)
        };
        assert_eq!(path, "connection.schedule.days");
        assert_eq!(allowed, &["mon", "tue", "wed", "thu", "fri", "sat", "sun"]);
        assert_eq!(error.position, at(2, 27), "{raw}");
    }
}

#[test]
fn days_must_be_a_list() {
    assert_eq!(
        kind("connection:\n  schedule: { days: mon }\n"),
        ContentErrorKind::TypeMismatch {
            path: "connection.schedule.days".into(),
            expected: ValueKind::Sequence
        }
    );
}

#[test]
fn unknown_schedule_keys_are_warnings() {
    let (settings, warnings) = decode("connection:\n  schedule: { enabled: true, holidays: [] }\n");
    assert!(settings.connection.schedule.enabled);
    assert_eq!(
        warnings,
        [warning(unknown("connection.schedule.holidays"), 2, 30)]
    );
}

#[test]
fn a_change_sets_its_value_and_keeps_the_others() {
    type Expected = Box<dyn Fn(&mut FileSettings)>;
    let cases: Vec<(SettingChange, Expected)> = vec![
        (
            SettingChange::Username("alice".into()),
            Box::new(|s| s.vpn.username = "alice".into()),
        ),
        (
            SettingChange::GmailAddress("me@example.com".into()),
            Box::new(|s| s.otp.gmail_address = "me@example.com".into()),
        ),
        (
            SettingChange::OtpMethod(OtpMethod::GmailApi),
            Box::new(|s| s.otp.method = OtpMethod::GmailApi),
        ),
        (
            SettingChange::AutoConnectOnLaunch(true),
            Box::new(|s| s.connection.auto_connect_on_launch = true),
        ),
        (
            SettingChange::SessionMaxMinutes(200),
            Box::new(|s| s.connection.session_max_minutes = 200),
        ),
        (
            SettingChange::ProactiveReconnect(true),
            Box::new(|s| s.connection.proactive_reconnect = true),
        ),
        (
            SettingChange::ProactiveMarginMinutes(9),
            Box::new(|s| s.connection.proactive_margin_minutes = 9),
        ),
        (
            SettingChange::Schedule(false),
            Box::new(|s| s.connection.schedule.enabled = false),
        ),
        (
            SettingChange::ScheduleDay {
                day: Weekday::Tue,
                selected: true,
            },
            Box::new(|s| {
                s.connection.schedule.days =
                    vec![Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Sat];
            }),
        ),
        (
            SettingChange::ScheduleHours {
                start: time(7, 0),
                end: time(20, 0),
            },
            Box::new(|s| {
                s.connection.schedule.start = time(7, 0);
                s.connection.schedule.end = time(20, 0);
            }),
        ),
        (
            SettingChange::AwayMinutes(30),
            Box::new(|s| s.connection.schedule.away_minutes = 30),
        ),
        (
            SettingChange::ExceptionNetworks(strings(&["10.21.0.0/16"])),
            Box::new(|s| s.exception_rules.networks = vec![net("10.21.0.0/16")]),
        ),
        (
            SettingChange::ExceptionTargets(strings(&["10.30.161.17", "10.30.170.0/24"])),
            Box::new(|s| {
                s.exception_rules.targets = vec![net("10.30.161.17"), net("10.30.170.0/24")];
            }),
        ),
    ];
    for (change, expected) in cases {
        let mut settings = non_default();
        expected(&mut settings);
        assert_eq!(
            save(&good(non_default()), &change),
            Ok(Update::Write(settings)),
            "{change:?}"
        );
    }
}

#[test]
fn a_value_the_same_as_the_files_changes_nothing() {
    for change in [
        SettingChange::Server("vpn.example.com:8443".into()),
        SettingChange::Username("bob".into()),
        SettingChange::OtpMethod(OtpMethod::Imap),
        SettingChange::SessionMaxMinutes(175),
        SettingChange::ScheduleDay {
            day: Weekday::Mon,
            selected: true,
        },
        SettingChange::ScheduleDay {
            day: Weekday::Sun,
            selected: false,
        },
        SettingChange::ExceptionTargets(strings(&["10.30.161.16/32", "10.30.170.0/24"])),
        SettingChange::OpenAtLogin(true),
    ] {
        assert_eq!(
            save(&good(non_default()), &change),
            Ok(Update::Unchanged(non_default())),
            "{change:?}"
        );
    }
}

#[test]
fn without_a_file_a_change_starts_from_the_defaults() {
    assert_eq!(
        save(&Reading::Absent, &SettingChange::Username("bob".into())),
        Ok(Update::Write(changed(|s| s.vpn.username = "bob".into())))
    );
    assert_eq!(
        save(&Reading::Absent, &SettingChange::Username(String::new())),
        Ok(Update::Unchanged(FileSettings::default()))
    );
}

#[test]
fn a_file_with_an_error_is_not_written_over() {
    let change = SettingChange::Username("bob".into());
    assert_eq!(
        save(&reading("schema_version: 2\n"), &change),
        Err(SaveFailureReason::NewerSchemaVersion)
    );
    assert_eq!(
        save(&reading("vpn: [\n"), &change),
        Err(SaveFailureReason::FileHasError)
    );
    assert_eq!(
        save(&reading("vpn:\n  port: 0\n"), &change),
        Err(SaveFailureReason::FileHasError)
    );
    assert_eq!(
        save(&read(Err(FileError::NotRegularFile)), &change),
        Err(SaveFailureReason::FileHasError)
    );
}

#[test]
fn the_server_field_is_a_host_and_an_optional_port() {
    let base = good(changed(|s| {
        s.vpn.host = "vpn.example.com".into();
        s.vpn.trusted_cert_pins = vec![pin('A')];
    }));
    let server = |text: &str| save(&base, &SettingChange::Server(text.into()));
    let written = |host: &str, port| -> Result<Update, SaveFailureReason> {
        Ok(Update::Write(changed(|s| {
            s.vpn.host = host.into();
            s.vpn.port = port;
        })))
    };
    assert_eq!(
        server("vpn.example.com:8443"),
        written("vpn.example.com", 8443)
    );
    assert_eq!(
        server("other.example.com"),
        written("other.example.com", 443)
    );
    assert_eq!(server("10.30.161.16:1"), written("10.30.161.16", 1));
    assert_eq!(server("gw:65535"), written("gw", 65_535));
    assert_eq!(server(""), written("", 443));
    assert_eq!(server(":8443"), written("", 8443));
    let invalid =
        |problem| -> Result<Update, SaveFailureReason> { Err(SaveFailureReason::Value(problem)) };
    for text in [
        "vpn.example.com:0",
        "vpn.example.com:65536",
        "vpn.example.com:https",
        "vpn.example.com:",
        "vpn.example.com:-1",
    ] {
        assert_eq!(server(text), invalid(ValueProblem::InvalidPort), "{text}");
    }
    for (text, problem) in [
        (
            "https://vpn.example.com:443".to_owned(),
            HostProblem::NotHostNameOrIpv4Address,
        ),
        (
            "vpn.example.com/:443".to_owned(),
            HostProblem::NotHostNameOrIpv4Address,
        ),
        (
            "vpn example".to_owned(),
            HostProblem::NotHostNameOrIpv4Address,
        ),
        (
            " vpn.example.com".to_owned(),
            HostProblem::NotHostNameOrIpv4Address,
        ),
        ("a".repeat(254), HostProblem::TooLong),
    ] {
        assert_eq!(
            server(&text),
            invalid(ValueProblem::Host(problem)),
            "{text}"
        );
    }
}

#[test]
fn a_new_server_clears_the_certificate_pins_and_the_same_one_keeps_them() {
    let base = good(non_default());
    let pins_after = |text: &str| match save(&base, &SettingChange::Server(text.into())) {
        Ok(Update::Write(settings) | Update::Unchanged(settings)) => settings.vpn.trusted_cert_pins,
        other => panic!("{text}: {other:?}"),
    };
    assert_eq!(pins_after("vpn.example.com:8443"), [pin('A'), pin('E')]);
    assert_eq!(pins_after("vpn.example.com"), [] as [String; 0]);
    assert_eq!(pins_after("other.example.com:8443"), [] as [String; 0]);
}

#[test]
fn the_server_cannot_be_an_exception_target() {
    let base = good(non_default());
    assert_eq!(
        save(&base, &SettingChange::Server("10.30.161.16".into())),
        Err(SaveFailureReason::Value(
            ValueProblem::ServerIsExceptionTarget
        ))
    );
    assert!(matches!(
        save(&base, &SettingChange::Server("10.30.170.5:8443".into())),
        Ok(Update::Write(_))
    ));
}

#[test]
fn account_values_take_any_text_without_control_characters() {
    for change in [SettingChange::Username, SettingChange::GmailAddress] {
        let save_text = |text: &str| save(&Reading::Absent, &change(text.into()));
        for text in [" bob ", "\u{D55C}\u{AE00}", "a@b", "\u{1F680}"] {
            assert!(matches!(save_text(text), Ok(Update::Write(_))), "{text:?}");
        }
        assert_eq!(
            save_text(""),
            Ok(Update::Unchanged(FileSettings::default()))
        );
        for (text, problem) in [
            ("a\u{7}b", ValueProblem::Text(TextProblem::ControlCharacter)),
            ("a\tb", ValueProblem::Text(TextProblem::ControlCharacter)),
            ("a\u{85}", ValueProblem::Text(TextProblem::ControlCharacter)),
            (
                "a\u{2028}b",
                ValueProblem::InvalidCharacter { scalar: 0x2028 },
            ),
            (
                "\u{FEFF}bob",
                ValueProblem::InvalidCharacter { scalar: 0xFEFF },
            ),
            (
                "\u{FDD0}",
                ValueProblem::InvalidCharacter { scalar: 0xFDD0 },
            ),
        ] {
            assert_eq!(
                save_text(text),
                Err(SaveFailureReason::Value(problem)),
                "{text:?}"
            );
        }
    }
}

#[test]
fn numbers_must_be_within_their_ranges() {
    let out_of_range = |minimum, maximum| -> Result<Update, SaveFailureReason> {
        Err(SaveFailureReason::Value(ValueProblem::OutOfRange {
            minimum,
            maximum,
        }))
    };
    for (change, expected) in [
        (SettingChange::SessionMaxMinutes(9), out_of_range(10, 1440)),
        (
            SettingChange::SessionMaxMinutes(1441),
            out_of_range(10, 1440),
        ),
        (
            SettingChange::SessionMaxMinutes(i64::MIN),
            out_of_range(10, 1440),
        ),
        (
            SettingChange::ProactiveMarginMinutes(0),
            out_of_range(1, 60),
        ),
        (
            SettingChange::ProactiveMarginMinutes(61),
            out_of_range(1, 60),
        ),
        (SettingChange::AwayMinutes(0), out_of_range(1, 1440)),
        (SettingChange::AwayMinutes(1441), out_of_range(1, 1440)),
    ] {
        assert_eq!(save(&Reading::Absent, &change), expected, "{change:?}");
    }
    for change in [
        SettingChange::SessionMaxMinutes(10),
        SettingChange::SessionMaxMinutes(1440),
        SettingChange::ProactiveMarginMinutes(1),
        SettingChange::ProactiveMarginMinutes(60),
        SettingChange::AwayMinutes(1),
        SettingChange::AwayMinutes(1440),
    ] {
        assert!(
            matches!(save(&Reading::Absent, &change), Ok(Update::Write(_))),
            "{change:?}"
        );
    }
}

#[test]
fn the_margin_must_stay_less_than_the_session() {
    let margin_30 = good(changed(|s| s.connection.proactive_margin_minutes = 30));
    assert_eq!(
        save(&margin_30, &SettingChange::SessionMaxMinutes(30)),
        Err(SaveFailureReason::Value(
            ValueProblem::MarginNotLessThanSession {
                margin: 30,
                session: 30
            }
        ))
    );
    assert!(matches!(
        save(&margin_30, &SettingChange::SessionMaxMinutes(31)),
        Ok(Update::Write(_))
    ));
    let session_20 = good(changed(|s| s.connection.session_max_minutes = 20));
    assert_eq!(
        save(&session_20, &SettingChange::ProactiveMarginMinutes(20)),
        Err(SaveFailureReason::Value(
            ValueProblem::MarginNotLessThanSession {
                margin: 20,
                session: 20
            }
        ))
    );
    assert!(matches!(
        save(&session_20, &SettingChange::ProactiveMarginMinutes(19)),
        Ok(Update::Write(_))
    ));
}

#[test]
fn the_schedule_end_must_be_after_its_start() {
    let hours = |start, end| {
        save(
            &Reading::Absent,
            &SettingChange::ScheduleHours { start, end },
        )
    };
    let invalid =
        |problem| -> Result<Update, SaveFailureReason> { Err(SaveFailureReason::Value(problem)) };
    assert_eq!(
        hours(time(18, 0), time(9, 0)),
        invalid(ValueProblem::EndNotAfterStart {
            start: time(18, 0),
            end: time(9, 0)
        })
    );
    assert_eq!(
        hours(time(9, 0), time(9, 0)),
        invalid(ValueProblem::EndNotAfterStart {
            start: time(9, 0),
            end: time(9, 0)
        })
    );
    for (start, end) in [
        (time(24, 0), time(9, 0)),
        (time(9, 60), time(18, 0)),
        (time(9, 0), time(24, 0)),
        (time(9, 0), time(18, 60)),
    ] {
        assert_eq!(hours(start, end), invalid(ValueProblem::InvalidTime));
    }
    assert_eq!(
        hours(time(0, 0), time(23, 59)),
        Ok(Update::Write(changed(|s| {
            s.connection.schedule.start = time(0, 0);
            s.connection.schedule.end = time(23, 59);
        })))
    );
}

#[test]
fn schedule_days_are_added_and_removed_monday_first() {
    let day = |reading: &Reading, day, selected| match save(
        reading,
        &SettingChange::ScheduleDay { day, selected },
    ) {
        Ok(Update::Write(settings)) => settings.connection.schedule.days,
        other => panic!("{day:?}: {other:?}"),
    };
    assert_eq!(
        day(&Reading::Absent, Weekday::Sun, true),
        [
            Weekday::Mon,
            Weekday::Tue,
            Weekday::Wed,
            Weekday::Thu,
            Weekday::Fri,
            Weekday::Sun
        ]
    );
    assert_eq!(
        day(&Reading::Absent, Weekday::Wed, false),
        [Weekday::Mon, Weekday::Tue, Weekday::Thu, Weekday::Fri]
    );
    let monday_only = good(changed(|s| s.connection.schedule.days = vec![Weekday::Mon]));
    assert_eq!(day(&monday_only, Weekday::Mon, false), []);
}

#[test]
fn every_exception_row_with_a_problem_is_reported_in_row_order() {
    let base = good(changed(|s| s.vpn.host = "10.30.161.16".into()));
    let rows = strings(&[
        "10.30.161.16",
        "10.30.161",
        "10.30.170.0/24",
        "10.30.170.0/24",
        "10.30.170.16",
        "10.0.0.0/7",
        "127.0.0.1",
        "10.40.0.1/16",
        "",
    ]);
    assert_eq!(
        save(&base, &SettingChange::ExceptionTargets(rows)),
        Err(SaveFailureReason::Rows(vec![
            row_problem(0, RowProblemKind::VpnServerAddress),
            row_problem(1, RowProblemKind::Malformed),
            row_problem(3, RowProblemKind::Duplicate),
            row_problem(4, RowProblemKind::Rule(RuleProblem::Overlapping)),
            row_problem(5, RowProblemKind::Rule(RuleProblem::PrefixTooShort)),
            row_problem(6, RowProblemKind::Rule(RuleProblem::Unroutable)),
            row_problem(7, RowProblemKind::Rule(RuleProblem::HostBitsSet)),
            row_problem(8, RowProblemKind::Malformed),
        ]))
    );
}

#[test]
fn the_networks_may_hold_the_servers_address() {
    let base = good(changed(|s| s.vpn.host = "10.30.161.16".into()));
    assert_eq!(
        save(
            &base,
            &SettingChange::ExceptionNetworks(strings(&["10.30.161.16", "10.30.161.16"]))
        ),
        Err(SaveFailureReason::Rows(vec![row_problem(
            1,
            RowProblemKind::Duplicate
        )]))
    );
    assert_eq!(
        save(
            &base,
            &SettingChange::ExceptionNetworks(strings(&["10.30.161.16"]))
        ),
        Ok(Update::Write(changed(|s| {
            s.vpn.host = "10.30.161.16".into();
            s.exception_rules.networks = vec![net("10.30.161.16")];
        })))
    );
}

#[test]
fn too_many_rows_are_reported_at_the_row_past_the_limit() {
    let targets =
        |rows: Vec<String>| save(&Reading::Absent, &SettingChange::ExceptionTargets(rows));
    assert!(matches!(targets(hosts(100)), Ok(Update::Write(_))));
    let too_many = |index| row_problem(index, RowProblemKind::Rule(RuleProblem::TooMany));
    assert_eq!(
        targets(hosts(101)),
        Err(SaveFailureReason::Rows(vec![too_many(100)]))
    );
    assert_eq!(
        targets([vec!["x".to_owned()], hosts(101)].concat()),
        Err(SaveFailureReason::Rows(vec![
            row_problem(0, RowProblemKind::Malformed),
            too_many(101),
        ]))
    );
    assert_eq!(
        targets([hosts(100), vec!["127.0.0.1".to_owned()]].concat()),
        Err(SaveFailureReason::Rows(vec![too_many(100)]))
    );
}

#[test]
fn settings_without_a_server_address_are_not_loaded() {
    let found = ExistingClientSettings {
        host: None,
        ..found()
    };
    for reading in [Reading::Absent, reading("vpn: [\n")] {
        assert_eq!(
            import(&reading, &found),
            Err(ExistingSettingsFailure::NoServerAddress)
        );
    }
}

#[test]
fn a_file_with_an_error_takes_no_existing_settings() {
    assert_eq!(
        import(&reading("vpn: [\n"), &found()),
        Err(ExistingSettingsFailure::Save(
            SaveFailureReason::FileHasError
        ))
    );
    assert_eq!(
        import(&reading("schema_version: 2\n"), &found()),
        Err(ExistingSettingsFailure::Save(
            SaveFailureReason::NewerSchemaVersion
        ))
    );
}

#[test]
fn the_existing_settings_are_put_in_by_the_save_rules() {
    assert_eq!(
        import(&Reading::Absent, &found()),
        Ok(Update::Write(changed(|s| {
            s.vpn.host = "vpn.example.com".into();
            s.vpn.port = 8443;
            s.vpn.username = "bob".into();
            s.vpn.trusted_cert_pins = vec![pin('I')];
        })))
    );
    let without_username = ExistingClientSettings {
        username: None,
        ..found()
    };
    let Ok(Update::Write(settings)) = import(
        &good(changed(|s| s.vpn.username = "alice".into())),
        &without_username,
    ) else {
        panic!("not written");
    };
    assert_eq!(settings.vpn.username, "alice");
    for (found, problem) in [
        (
            ExistingClientSettings {
                host: Some("vpn example".into()),
                ..found()
            },
            ValueProblem::Host(HostProblem::NotHostNameOrIpv4Address),
        ),
        (
            ExistingClientSettings {
                username: Some("a\u{1}b".into()),
                ..found()
            },
            ValueProblem::Text(TextProblem::ControlCharacter),
        ),
        (
            ExistingClientSettings {
                host: Some("10.30.161.16".into()),
                ..found()
            },
            ValueProblem::ServerIsExceptionTarget,
        ),
    ] {
        assert_eq!(
            import(&good(non_default()), &found),
            Err(ExistingSettingsFailure::Save(SaveFailureReason::Value(
                problem
            )))
        );
    }
}

#[test]
fn existing_pins_go_in_front_for_the_same_server_and_replace_them_for_another() {
    let pins_after = |found: &ExistingClientSettings| match import(&good(non_default()), found) {
        Ok(Update::Write(settings) | Update::Unchanged(settings)) => settings.vpn.trusted_cert_pins,
        other => panic!("{other:?}"),
    };
    let with_pins = |host: &str, port, pins: &[char]| ExistingClientSettings {
        host: Some(host.into()),
        port,
        certificate_pins: pins.iter().map(|&fill| pin(fill)).collect(),
        ..found()
    };
    assert_eq!(
        pins_after(&with_pins("vpn.example.com", 8443, &['I', 'A'])),
        [pin('I'), pin('A'), pin('E')]
    );
    assert_eq!(
        pins_after(&with_pins("vpn.example.com", 8443, &['I', 'M', 'Q'])),
        [pin('I'), pin('M'), pin('Q'), pin('A')]
    );
    assert_eq!(
        pins_after(&with_pins("other.example.com", 8443, &['I'])),
        [pin('I')]
    );
    assert_eq!(
        pins_after(&with_pins(
            "vpn.example.com",
            443,
            &['I', 'M', 'Q', 'U', 'A']
        )),
        [pin('I'), pin('M'), pin('Q'), pin('U')]
    );
    assert_eq!(
        import(
            &good(non_default()),
            &with_pins("vpn.example.com", 8443, &['A'])
        ),
        Ok(Update::Unchanged(non_default()))
    );
}

#[test]
fn what_was_loaded_is_read_from_the_settings_after_the_load() {
    assert_eq!(
        loaded_existing(&found(), &non_default()),
        LoadedExistingSettings {
            source: "/home/bob/.config/openfortivpn/config".into(),
            host: "vpn.example.com".into(),
            port: 8443,
            username: "bob".into(),
            password_found: true,
            certificate_count: 2,
            ignored_keys: strings(&["realm", "set-dns"]),
        }
    );
    let without_password = ExistingClientSettings {
        password: None,
        ..found()
    };
    assert!(!loaded_existing(&without_password, &non_default()).password_found);
}

#[test]
fn a_write_failure_is_the_os_error_or_a_file_with_an_error() {
    let os_error = OsError {
        code: Some(28),
        text: "No space left on device".into(),
    };
    assert_eq!(
        write_failure(FileError::Os(os_error.clone())),
        SaveFailureReason::Write(os_error)
    );
    assert_eq!(
        write_failure(FileError::NotRegularFile),
        SaveFailureReason::FileHasError
    );
    assert_eq!(
        write_failure(FileError::DanglingSymlink),
        SaveFailureReason::FileHasError
    );
}

#[test]
fn the_view_shows_every_value_with_the_ui_spellings_and_ranges() {
    let minutes = |value, minimum, maximum| Minutes {
        value,
        minimum,
        maximum,
    };
    assert_eq!(
        view(
            &non_default(),
            OpenAtLogin::On {
                requires_approval: true
            },
            true
        ),
        Settings {
            vpn: VpnSettings {
                host: "vpn.example.com".into(),
                port: 8443,
                server_text: "vpn.example.com:8443".into(),
                username: "bob".into(),
                dtls: true,
                trusted_cert_pins: vec![pin('A'), pin('E')],
            },
            otp: OtpSettings {
                gmail_address: "otp@example.com".into(),
                method: OtpMethod::Imap,
            },
            connection: ConnectionSettings {
                auto_connect_on_launch: false,
                session_max_minutes: minutes(175, 10, 1440),
                proactive_reconnect: false,
                proactive_margin_minutes: minutes(7, 1, 60),
                schedule: Schedule {
                    enabled: true,
                    days: vec![Weekday::Mon, Weekday::Wed, Weekday::Sat],
                    start: time(8, 30),
                    end: time(19, 5),
                    away_minutes: minutes(90, 1, 1440),
                },
            },
            exception_rules: ExceptionRules {
                networks: vec![net("10.20.161.0/24")],
                targets: vec![net("10.30.161.16"), net("10.30.170.0/24")],
                network_rows: strings(&["10.20.161.0/24"]),
                target_rows: strings(&["10.30.161.16", "10.30.170.0/24"]),
            },
            open_at_login: OpenAtLogin::On {
                requires_approval: true,
            },
            file_has_error: true,
        }
    );
    let default_port = view(
        &changed(|s| s.vpn.host = "vpn.example.com".into()),
        OpenAtLogin::Off,
        false,
    );
    assert_eq!(default_port.vpn.server_text, "vpn.example.com");
    assert_eq!(default_port.vpn.port, 443);
}

#[test]
fn an_entry_is_written_without_32_for_a_host() {
    for (entry, text) in [
        (net("10.1.2.3"), "10.1.2.3"),
        (net("10.1.2.3/32"), "10.1.2.3"),
        (net("10.1.0.0/16"), "10.1.0.0/16"),
        (net("10.0.0.0/8"), "10.0.0.0/8"),
        (net("0.0.0.0/0"), "0.0.0.0/0"),
    ] {
        assert_eq!(entry_text(entry), text);
        assert_eq!(parse_entry(&entry_text(entry)), Some(entry));
    }
}

#[test]
fn existing_settings_are_loaded_at_start_only_without_a_file_anywhere() {
    let failed = OldLocation::MoveFailed {
        old: PathBuf::from("old/config.yaml"),
        error: io::Error::from(io::ErrorKind::PermissionDenied),
    };
    assert!(imports_at_start(&Reading::Absent, &OldLocation::Nothing));
    assert!(imports_at_start(&Reading::Absent, &OldLocation::Moved));
    assert!(!imports_at_start(&Reading::Absent, &failed));
    assert!(!imports_at_start(
        &good(FileSettings::default()),
        &OldLocation::Nothing
    ));
    assert!(!imports_at_start(&reading("vpn: [\n"), &OldLocation::Moved));
}

#[test]
fn opening_at_login_is_unavailable_to_a_copy_that_is_not_installed() {
    let on = OpenAtLogin::On {
        requires_approval: false,
    };
    assert_eq!(open_at_login(true, on), on);
    assert_eq!(open_at_login(true, OpenAtLogin::Off), OpenAtLogin::Off);
    assert_eq!(open_at_login(false, on), OpenAtLogin::Unavailable);
    assert!(registers_at_start(OpenAtLogin::Off, false));
    assert!(registers_at_start(on, false));
    assert!(!registers_at_start(OpenAtLogin::Off, true));
    assert!(!registers_at_start(OpenAtLogin::Unavailable, false));
}

#[test]
fn turning_opening_at_login_on_or_off_is_judged_by_the_state_after() {
    let os_error = OsError {
        code: Some(-1),
        text: "denied".into(),
    };
    let on = |requires_approval| OpenAtLogin::On { requires_approval };
    assert_eq!(open_at_login_outcome(true, on(false), Ok(())), Ok(()));
    assert_eq!(open_at_login_outcome(true, on(true), Ok(())), Ok(()));
    assert_eq!(
        open_at_login_outcome(true, on(false), Err(os_error.clone())),
        Ok(())
    );
    assert_eq!(
        open_at_login_outcome(false, OpenAtLogin::Off, Err(os_error.clone())),
        Ok(())
    );
    assert_eq!(
        open_at_login_outcome(true, OpenAtLogin::Off, Err(os_error.clone())),
        Err(os_error.clone())
    );
    assert_eq!(
        open_at_login_outcome(false, on(true), Err(os_error.clone())),
        Err(os_error)
    );
    assert_eq!(
        open_at_login_outcome(true, OpenAtLogin::Off, Ok(())),
        Err(OsError {
            code: None,
            text: String::new()
        })
    );
}

#[test]
fn config_yaml_is_checked_after_a_quiet_time_or_at_the_longest_wait() {
    let start = Instant::now();
    let after = |milliseconds| start + Duration::from_millis(milliseconds);
    let first = note_notice(None, start);
    assert_eq!(
        first,
        Burst {
            first: start,
            latest: start
        }
    );
    assert_eq!(check_time(first), after(100));
    let second = note_notice(Some(first), after(50));
    assert_eq!(
        second,
        Burst {
            first: start,
            latest: after(50)
        }
    );
    assert_eq!(check_time(second), after(150));
    let late = note_notice(Some(second), after(1_950));
    assert_eq!(check_time(late), after(2_000));
}

fn facts(folder: Option<&str>, parent: Option<&str>, file: Option<&str>) -> PathFacts {
    PathFacts {
        folder: folder.map(PathBuf::from),
        parent: parent.map(PathBuf::from),
        file: file.map(PathBuf::from),
    }
}

fn paths(texts: &[&str]) -> Vec<PathBuf> {
    texts.iter().map(PathBuf::from).collect()
}

#[test]
fn the_folder_of_config_yaml_is_watched_while_it_is_there() {
    let config_path = Path::new("/home/bob/.config/FortiVPNManager/config.yaml");
    let folder = Path::new("/home/bob/.config/FortiVPNManager");
    for file in [None, Some(config_path)] {
        assert_eq!(
            watch_targets(
                config_path,
                &PathFacts {
                    folder: Some(folder.to_path_buf()),
                    parent: Some(PathBuf::from("/home/bob/.config")),
                    file: file.map(Path::to_path_buf),
                }
            ),
            WatchTargets {
                folders: vec![folder.to_path_buf()],
                paths: vec![folder.join("config.yaml")],
            }
        );
    }
    assert_eq!(
        watch_targets(
            config_path,
            &facts(Some("/data/settings"), Some("/data"), None)
        ),
        WatchTargets {
            folders: paths(&["/data/settings"]),
            paths: vec![Path::new("/data/settings").join("config.yaml")],
        }
    );
}

#[test]
fn the_parent_is_watched_while_the_folder_is_missing_and_nothing_higher() {
    let config_path = Path::new("/home/bob/.config/FortiVPNManager/config.yaml");
    assert_eq!(
        watch_targets(config_path, &facts(None, Some("/home/bob/.config"), None)),
        WatchTargets {
            folders: paths(&["/home/bob/.config"]),
            paths: vec![Path::new("/home/bob/.config").join("FortiVPNManager")],
        }
    );
    assert_eq!(
        watch_targets(config_path, &facts(None, None, None)),
        WatchTargets {
            folders: Vec::new(),
            paths: Vec::new(),
        }
    );
}

#[test]
fn the_folder_of_the_file_a_symbolic_link_leads_to_is_watched_too() {
    let config_path = Path::new("/home/bob/.config/FortiVPNManager/config.yaml");
    let folder = Path::new("/home/bob/.config/FortiVPNManager");
    assert_eq!(
        watch_targets(
            config_path,
            &facts(
                Some("/home/bob/.config/FortiVPNManager"),
                Some("/home/bob/.config"),
                Some("/home/bob/dotfiles/fvm.yaml"),
            )
        ),
        WatchTargets {
            folders: vec![folder.to_path_buf(), PathBuf::from("/home/bob/dotfiles")],
            paths: vec![
                folder.join("config.yaml"),
                PathBuf::from("/home/bob/dotfiles/fvm.yaml")
            ],
        }
    );
    let beside = folder.join("other.yaml");
    assert_eq!(
        watch_targets(
            config_path,
            &PathFacts {
                folder: Some(folder.to_path_buf()),
                parent: Some(PathBuf::from("/home/bob/.config")),
                file: Some(beside.clone()),
            }
        ),
        WatchTargets {
            folders: vec![folder.to_path_buf()],
            paths: vec![folder.join("config.yaml"), beside],
        }
    );
}

#[test]
fn a_notice_matters_when_it_names_a_watched_path() {
    let targets = WatchTargets {
        folders: paths(&["/home/bob/.config/FortiVPNManager"]),
        paths: paths(&[
            "/home/bob/.config/FortiVPNManager/config.yaml",
            "/home/bob/dotfiles/fvm.yaml",
        ]),
    };
    assert!(notice_matters(
        &paths(&[
            "/home/bob/.config/FortiVPNManager/config.yaml.tmp",
            "/home/bob/.config/FortiVPNManager/config.yaml"
        ]),
        &targets
    ));
    assert!(notice_matters(
        &paths(&["/home/bob/dotfiles/fvm.yaml"]),
        &targets
    ));
    assert!(!notice_matters(
        &paths(&["/home/bob/.config/FortiVPNManager/config.yaml.tmp"]),
        &targets
    ));
    assert!(!notice_matters(&[], &targets));
}
