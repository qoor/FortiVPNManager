use fvm_user_protocol::ui::Secret;

use super::{lines, strtol_port};
use crate::config::migration::ExistingClientSettings;

const SOURCE: &str = "/Users/alice/.config/openfortivpn/config";
const DIGEST_A: &str = "4d1b72371c42a69bd949048883897aa673059f2e7b1cc992a650584132aae8f3";
const DIGEST_B: &str = "e0ef56d6eb603d9ffe87e74c28b8210b0ea93839e2ea4fb64f1fc2c66e95e391";
const PIN_A: &str = "pin-sha256:VU1WXtWqa2dQMFah3Sd01wcu+T+caKs4wthkccwXx3A=";
const PIN_B: &str = "pin-sha256:AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

fn parse(text: &str) -> ExistingClientSettings {
    super::parse(SOURCE.to_owned(), text.as_bytes())
}

fn empty() -> ExistingClientSettings {
    ExistingClientSettings {
        source: SOURCE.to_owned(),
        host: None,
        port: 443,
        username: None,
        password: None,
        certificate_pins: vec![],
        ignored_keys: vec![],
    }
}

fn password(settings: &ExistingClientSettings) -> Option<&str> {
    settings.password.as_ref().map(Secret::expose)
}

#[test]
fn every_value_of_a_typical_file_is_taken_and_other_keys_are_ignored() {
    let settings = parse(&format!(
        "host = 203.0.113.10\nport = 8443\nusername = alice\npassword = s3cr3t\ntrusted-cert = {PIN_A}\ninsecure-cert = 1"
    ));
    assert_eq!(
        settings,
        ExistingClientSettings {
            host: Some("203.0.113.10".to_owned()),
            port: 8443,
            username: Some("alice".to_owned()),
            password: Some(Secret::new("s3cr3t".to_owned())),
            certificate_pins: vec![PIN_A.to_owned()],
            ignored_keys: vec!["insecure-cert".to_owned()],
            ..empty()
        }
    );
}

#[test]
fn an_ignored_key_before_other_keys_does_not_stop_reading() {
    let settings = parse(&format!(
        "insecure-cert = 1\nhost = 203.0.113.10\nport = 8443\nusername = alice\npassword = s3cr3t\ntrusted-cert = {PIN_A}"
    ));
    assert_eq!(settings.host, Some("203.0.113.10".to_owned()));
    assert_eq!(settings.port, 8443);
    assert_eq!(settings.username, Some("alice".to_owned()));
    assert_eq!(password(&settings), Some("s3cr3t"));
    assert_eq!(settings.certificate_pins, [PIN_A]);
    assert_eq!(settings.ignored_keys, ["insecure-cert"]);
}

#[test]
fn ignored_keys_are_named_once_in_file_order() {
    let settings = parse(
        "set-dns = 0\npppd-use-peerdns = 1\nhost = vpn.example.com\notp = 123456\npppd = 1\nHost = upper.example.com\nset-dns = 1\nrealm = staff\nbogus = x",
    );
    assert_eq!(
        settings.ignored_keys,
        [
            "set-dns",
            "pppd-use-peerdns",
            "otp",
            "pppd",
            "Host",
            "realm",
            "bogus"
        ]
    );
    assert_eq!(settings.host, Some("vpn.example.com".to_owned()));
}

#[test]
fn a_missing_port_is_443() {
    assert_eq!(
        parse("host = vpn.example.com\nusername = alice\n").port,
        443
    );
}

#[test]
fn pins_are_kept_once_in_file_order() {
    let settings = parse(&format!(
        "trusted-cert = {PIN_B}\ntrusted-cert = {PIN_A}\ntrusted-cert = {PIN_B}\n"
    ));
    assert_eq!(settings.certificate_pins, [PIN_B, PIN_A]);
    assert_eq!(settings.ignored_keys, Vec::<String>::new());
}

#[test]
fn only_pin_sha256_values_are_taken_as_certificates() {
    for value in [
        DIGEST_A.to_owned(),
        DIGEST_B.to_uppercase(),
        DIGEST_A[..63].to_owned(),
        format!("{DIGEST_A}0"),
        format!("{} {}", &DIGEST_A[..32], &DIGEST_A[33..]),
        PIN_A.to_uppercase(),
        PIN_A.trim_end_matches('=').to_owned(),
        format!("{PIN_A}="),
        String::new(),
    ] {
        let settings = parse(&format!("trusted-cert = {PIN_A}\ntrusted-cert = {value}\n"));
        assert_eq!(settings.certificate_pins, [PIN_A], "{value:?}");
        assert_eq!(settings.ignored_keys, ["trusted-cert"], "{value:?}");
    }
}

#[test]
fn spacing_variants_crlf_and_bom_are_accepted() {
    for text in [
        "host=vpn.example.com\nport=8443\nusername=alice\n",
        "host = vpn.example.com\nport = 8443\nusername = alice\n",
        "  host   =   vpn.example.com   \n\tport\t=\t8443\t\nusername= alice\n",
        "host = vpn.example.com\r\nport = 8443\r\nusername = alice\r\n",
        "host = vpn.example.com\r\n\r\nport = 8443\r\n# comment\r\nusername = alice",
        "\u{FEFF}host = vpn.example.com\nport = 8443\nusername = alice\n",
    ] {
        assert_eq!(
            parse(text),
            ExistingClientSettings {
                host: Some("vpn.example.com".to_owned()),
                port: 8443,
                username: Some("alice".to_owned()),
                ..empty()
            },
            "{text:?}"
        );
    }
}

#[test]
fn comments_and_blank_lines_are_skipped_but_a_hash_inside_a_value_stays() {
    let settings = parse(
        "# openfortivpn config\n#host = commented.example.com\n   # indented comment = with equals sign\n\t\n\
         host = vpn.example.com\npassword = p#ss # not a comment",
    );
    assert_eq!(settings.host, Some("vpn.example.com".to_owned()));
    assert_eq!(password(&settings), Some("p#ss # not a comment"));
    assert_eq!(settings.ignored_keys, Vec::<String>::new());
}

#[test]
fn a_line_splits_at_the_first_equals_sign() {
    let settings = parse("password = a=b==\nusername==alice\n");
    assert_eq!(password(&settings), Some("a=b=="));
    assert_eq!(settings.username, Some("=alice".to_owned()));
}

#[test]
fn lines_without_a_key_are_skipped() {
    let mut bytes =
        b"host = vpn.example.com\nthis line has no equals sign\n= value without key\n".to_vec();
    bytes.extend([0xFF, b'=', b'1', b'\n']);
    bytes.extend(b"port = 8443");
    assert_eq!(
        super::parse(SOURCE.to_owned(), &bytes),
        ExistingClientSettings {
            host: Some("vpn.example.com".to_owned()),
            port: 8443,
            ..empty()
        }
    );
}

#[test]
fn later_lines_override_earlier_ones_and_empty_values_clear() {
    let settings = parse(
        "host = first.example.com\nhost = second.example.com\nusername = alice\nusername =\npassword = s3cr3t\npassword =\t",
    );
    assert_eq!(settings.host, Some("second.example.com".to_owned()));
    assert_eq!(settings.username, None);
    assert_eq!(settings.password, None);
    assert_eq!(settings.ignored_keys, Vec::<String>::new());
}

#[test]
fn a_refused_port_keeps_the_previous_value_and_is_named_as_ignored() {
    let settings = parse("port = 8443\nport = 0\nport = 70000\n");
    assert_eq!(settings.port, 8443);
    assert_eq!(settings.ignored_keys, ["port"]);
}

#[test]
fn ports_are_read_like_strtol_base_0() {
    for (value, expected) in [
        ("8443", 8443),
        ("1", 1),
        ("65535", 65535),
        ("+443", 443),
        ("8443 # office", 8443),
        ("8443abc", 8443),
        ("1e3", 1),
        ("0x20FB", 8443),
        ("0X20fb", 8443),
        ("010", 8),
        ("0443", 291),
        ("  443", 443),
        ("0x1bbz", 443),
        ("077", 63),
    ] {
        let settings = parse(&format!("port = {value}\n"));
        assert_eq!(settings.port, expected, "{value}");
        assert!(settings.ignored_keys.is_empty(), "{value}");
    }
}

#[test]
fn ports_openfortivpn_refuses_are_named_as_ignored() {
    for value in [
        "0",
        "-1",
        "-8443",
        "65536",
        "99999999999999999999999",
        "abc",
        "0x",
        "08443",
        "",
        "-0",
        "0xg",
        "00",
        "09",
        "+",
    ] {
        let settings = parse(&format!("port = {value}\n"));
        assert_eq!(settings.port, 443, "{value:?}");
        assert_eq!(settings.ignored_keys, ["port"], "{value:?}");
    }
}

#[test]
fn values_with_control_characters_are_named_as_ignored() {
    let settings = parse(
        "host = vpn\u{1B}[31m.example.com\nusername = ali\u{85}ce\nhost = vpn\u{2028}.example.com\n\
         username = al\u{FEFF}ice\nhost = vpn.\u{2029}example.com\npassword = tab\tinside",
    );
    assert_eq!(settings.host, None);
    assert_eq!(settings.username, None);
    assert_eq!(password(&settings), Some("tab\tinside"));
    assert_eq!(settings.ignored_keys, ["host", "username"]);
}

#[test]
fn an_unusable_value_keeps_the_previous_one() {
    let settings = parse("host = vpn.example.com\nhost = vpn\u{1B}.example.com\n");
    assert_eq!(settings.host, Some("vpn.example.com".to_owned()));
    assert_eq!(settings.ignored_keys, ["host"]);
}

#[test]
fn classic_mac_line_endings_do_not_give_a_host_with_carriage_returns() {
    let settings = parse("host = vpn.example.com\rport = 8443\r");
    assert_eq!(settings.host, None);
    assert_eq!(settings.port, 443);
    assert_eq!(settings.ignored_keys, ["host"]);
}

#[test]
fn a_nul_byte_makes_the_value_unusable() {
    let settings = parse("host = vpn\0.example.com\nport = 8443\n");
    assert_eq!(settings.host, None);
    assert_eq!(settings.port, 8443);
    assert_eq!(settings.ignored_keys, ["host"]);
}

#[test]
fn values_that_are_not_utf8_are_named_as_ignored_instead_of_decoded_lossily() {
    let mut bytes = b"host = vpn.example.com\npassword = caf".to_vec();
    bytes.push(0xE9);
    bytes.extend("\n\u{FF}key = 1\n".as_bytes());
    bytes.extend(b"username = alice\n");
    let settings = super::parse(SOURCE.to_owned(), &bytes);
    assert_eq!(settings.host, Some("vpn.example.com".to_owned()));
    assert_eq!(settings.password, None);
    assert_eq!(settings.username, Some("alice".to_owned()));
    assert_eq!(settings.ignored_keys, ["password", "\u{FF}key"]);
}

#[test]
fn empty_or_comment_only_files_give_nothing() {
    for text in ["", "\n", "\n\n\n", "# only a comment\n", "   "] {
        assert_eq!(parse(text), empty(), "{text:?}");
    }
}

#[test]
fn the_last_line_without_a_newline_is_read() {
    assert_eq!(
        parse("host = vpn.example.com\nusername = alice").username,
        Some("alice".to_owned())
    );
}

#[test]
fn lines_follow_getline() {
    assert_eq!(lines(b"a\n\nb"), [b"a".as_slice(), b"", b"b"]);
    assert_eq!(lines(b"a\n").len(), 1);
    assert_eq!(lines(b""), Vec::<&[u8]>::new());
    assert_eq!(lines(b"\n"), [b"".as_slice()]);
}

#[test]
fn ports_follow_strtol() {
    for (value, expected) in [
        ("443", Some(443)),
        ("  443", Some(443)),
        ("-0", None),
        ("0x1BB", Some(443)),
        ("0x1bbz", Some(443)),
        ("0xg", None),
        ("00", None),
        ("0", None),
        ("077", Some(63)),
        ("09", None),
        ("65535", Some(65_535)),
        ("65536", None),
        ("", None),
        ("+", None),
    ] {
        assert_eq!(strtol_port(value.as_bytes()), expected, "{value:?}");
    }
}
