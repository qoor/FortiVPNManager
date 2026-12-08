use std::net::Ipv4Addr;

use fvm_common_base::protocol::Ipv4Network;
use fvm_common_base::validation::entry_problem;
use fvm_user_protocol::ui::{OtpMethod, SettingsWarning, SettingsWarningKind, Weekday};

use crate::config::file::FileContent;
use crate::config::rules::{Reading, read};

use super::*;

fn read_back(text: &str) -> (FileSettings, Vec<SettingsWarning>) {
    let found = Ok(Some(FileContent {
        bytes: text.as_bytes().to_vec(),
        loose_mode: None,
    }));
    match read(found) {
        Reading::Good { settings, warnings } => (settings, warnings),
        other => panic!("{text:?} did not read: {other:?}"),
    }
}

fn assert_reads_back(settings: &FileSettings) {
    assert_eq!(
        read_back(&render(settings)),
        (settings.clone(), Vec::new()),
        "{settings:?}"
    );
}

fn time(hour: u8, minute: u8) -> TimeOfDay {
    TimeOfDay { hour, minute }
}

fn net(text: &str) -> Ipv4Network {
    let (address, prefix_length) = text.split_once('/').unwrap_or((text, "32"));
    Ipv4Network::new(address.parse().unwrap(), prefix_length.parse().unwrap()).unwrap()
}

fn pin(fill: char) -> String {
    format!("pin-sha256:{}=", fill.to_string().repeat(43))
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

#[test]
fn the_default_template_reads_back_as_the_defaults() {
    assert_reads_back(&FileSettings::default());
}

#[test]
fn settings_with_every_value_changed_read_back() {
    assert_reads_back(&non_default());
}

#[test]
fn the_default_template_body() {
    let text = render(&FileSettings::default());
    let body: Vec<&str> = text
        .split('\n')
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect();
    assert_eq!(
        body.join("\n"),
        r#"schema_version: 1
vpn:
  host: ""
  port: 443
  username: ""
  dtls: false
  trusted_cert_pins: []
otp:
  gmail_address: ""
  method: "gmail_api"
connection:
  auto_connect_on_launch: true
  session_max_minutes: 180
  proactive_reconnect: { enabled: true, margin_minutes: 5 }
  schedule: { enabled: false, days: [mon, tue, wed, thu, fri], start: "09:00", end: "18:00", away_minutes: 120 }
routes:
  networks: []
  bypass_vpn: []
"#
    );
    assert!(text.ends_with('\n'));
}

#[test]
fn every_key_has_a_comment() {
    let text = render(&FileSettings::default());
    let lines: Vec<&str> = text.lines().collect();
    for key in [
        "host:",
        "port:",
        "username:",
        "dtls:",
        "trusted_cert_pins:",
        "gmail_address:",
        "method:",
        "auto_connect_on_launch:",
        "session_max_minutes:",
        "proactive_reconnect:",
        "schedule:",
        "networks:",
        "bypass_vpn:",
    ] {
        let index = lines
            .iter()
            .position(|line| line.trim_start().starts_with(key))
            .unwrap();
        assert!(lines[index - 1].trim_start().starts_with('#'), "{key}");
    }
}

#[test]
fn certificate_values_are_a_block_list() {
    let text = render(&non_default());
    assert!(text.contains(&format!(
        "  trusted_cert_pins:\n    - \"{}\"\n    - \"{}\"\notp:\n",
        pin('A'),
        pin('E')
    )));
}

#[test]
fn exception_lists_are_block_lists_with_hosts_written_without_32() {
    let text = render(&non_default());
    assert!(text.contains("  networks:\n    - \"10.20.161.0/24\"\n  #"));
    assert!(text.ends_with("  bypass_vpn:\n    - \"10.30.161.16\"\n    - \"10.30.170.0/24\"\n"));
}

fn tricky_strings() -> Vec<String> {
    let mut strings: Vec<String> = [
        "",
        " ",
        "  leading",
        "trailing  ",
        "\"",
        "\\",
        "\\\"",
        "'",
        "''",
        "#",
        " # not a comment",
        "a: b",
        "a:b",
        "- item",
        "? key",
        "|",
        ">",
        "&anchor",
        "*alias",
        "!tag",
        "!!str",
        "%YAML",
        "@at",
        "`tick`",
        "{a: b}",
        "[1, 2]",
        "---",
        "...",
        "~",
        "null",
        "true",
        "no",
        "0443",
        "0x1BB",
        "2:30",
        "1e3",
        ".inf",
        "<<",
        "\u{D55C}\u{AE00} name",
        "e\u{301}",
        "\u{1F680}\u{1F1F0}\u{1F1F7}",
        "\u{A0}nbsp\u{A0}",
        "\u{E000}",
        "\u{FFFD}",
        "\u{10FFFD}",
        "a,b",
        "${HOME}",
        "user@example.com",
        "DOMAIN\\user",
    ]
    .iter()
    .map(std::string::ToString::to_string)
    .collect();
    strings.push("x".repeat(5000));
    strings
}

#[test]
fn account_texts_read_back_exactly() {
    for value in tricky_strings() {
        let mut settings = FileSettings::default();
        settings.vpn.username.clone_from(&value);
        settings.otp.gmail_address = value;
        assert_reads_back(&settings);
    }
}

#[test]
fn hosts_read_back_exactly() {
    for host in [
        "",
        "gw",
        "vpn.example.com",
        "VPN-1.Example.COM",
        "192.0.2.1",
    ] {
        let mut settings = FileSettings::default();
        settings.vpn.host = host.to_owned();
        assert_reads_back(&settings);
    }
}

#[test]
fn writing_is_stable() {
    let once = render(&non_default());
    assert_eq!(render(&read_back(&once).0), once);
}

#[test]
fn double_quoted_escapes() {
    for (value, expected) in [
        ("plain", r#""plain""#),
        (r#"say "hi""#, r#""say \"hi\"""#),
        (r"C:\dir", r#""C:\\dir""#),
        ("\u{D55C}\u{1F680}", "\"\u{D55C}\u{1F680}\""),
    ] {
        let mut settings = FileSettings::default();
        settings.vpn.username = value.into();
        assert!(
            render(&settings).contains(&format!("  username: {expected}\n")),
            "{value}"
        );
    }
}

/// `SplitMix64`: a small generator that gives the same numbers on every run.
struct Seeded(u64);

impl Seeded {
    fn next_number(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn range(&mut self, low: i64, high: i64) -> i64 {
        low + i64::try_from(self.next_number() % u64::try_from(high - low + 1).unwrap()).unwrap()
    }

    fn index(&mut self, length: usize) -> usize {
        usize::try_from(self.range(0, i64::try_from(length).unwrap() - 1)).unwrap()
    }

    fn coin(&mut self) -> bool {
        self.next_number() & 1 == 1
    }
}

/// Entries the common check takes, none of them `excluded`.
fn random_entries(rng: &mut Seeded, excluded: Option<Ipv4Network>) -> Vec<Ipv4Network> {
    let mut entries: Vec<Ipv4Network> = Vec::new();
    for _ in 0..rng.range(0, 10) {
        let prefix_length = u8::try_from(rng.range(8, 32)).unwrap();
        let first = u32::try_from(rng.range(1, 223)).unwrap();
        let rest = u32::try_from(rng.next_number() & 0xFF_FFFF).unwrap();
        let address = Ipv4Addr::from((first << 24) | rest);
        let entry = Ipv4Network::holding(address, prefix_length).unwrap();
        if entry_problem(&entry).is_none()
            && Some(entry) != excluded
            && !entries.iter().any(|other| other.overlaps(&entry))
        {
            entries.push(entry);
        }
    }
    entries
}

#[test]
fn random_settings_within_the_rules_read_back() {
    let mut rng = Seeded(0x5EED_F0F1);
    let pool: Vec<String> = tricky_strings()
        .into_iter()
        .filter(|text| text.chars().count() < 100)
        .collect();
    let hosts = ["", "gw", "vpn.example.com", "192.0.2.1", "10.30.161.16"];
    for _ in 0..300 {
        let mut text = || {
            (0..rng.range(0, 3))
                .map(|_| pool[rng.index(pool.len())].clone())
                .collect::<String>()
        };
        let mut settings = FileSettings::default();
        settings.vpn.username = text();
        settings.otp.gmail_address = text();
        settings.vpn.host = hosts[rng.index(hosts.len())].to_owned();
        settings.vpn.port = u16::try_from(rng.range(1, 65_535)).unwrap();
        settings.vpn.dtls = rng.coin();
        for _ in 0..rng.range(0, 4) {
            let mut encoded: String = (0..42)
                .map(|_| {
                    let alphabet =
                        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
                    char::from(alphabet[rng.index(alphabet.len())])
                })
                .collect();
            let last = b"AEIMQUYcgkosw048";
            encoded.push(char::from(last[rng.index(last.len())]));
            let pin = format!("pin-sha256:{encoded}=");
            if !settings.vpn.trusted_cert_pins.contains(&pin) {
                settings.vpn.trusted_cert_pins.push(pin);
            }
        }
        settings.otp.method = if rng.coin() {
            OtpMethod::Imap
        } else {
            OtpMethod::GmailApi
        };
        let session = rng.range(10, 1440);
        let start = rng.range(0, 24 * 60 - 2);
        let end = rng.range(start + 1, 24 * 60 - 1);
        let minute_of_day = |minutes: i64| TimeOfDay {
            hour: u8::try_from(minutes / 60).unwrap(),
            minute: u8::try_from(minutes % 60).unwrap(),
        };
        let connection = &mut settings.connection;
        connection.auto_connect_on_launch = rng.coin();
        connection.session_max_minutes = session;
        connection.proactive_reconnect = rng.coin();
        connection.proactive_margin_minutes = rng.range(1, 60.min(session - 1));
        connection.schedule.enabled = rng.coin();
        connection.schedule.days = WEEKDAYS
            .iter()
            .map(|&(_, day)| day)
            .filter(|_| rng.coin())
            .collect();
        connection.schedule.start = minute_of_day(start);
        connection.schedule.end = minute_of_day(end);
        connection.schedule.away_minutes = rng.range(1, 1440);
        let server = settings
            .vpn
            .host
            .parse()
            .ok()
            .and_then(|address| Ipv4Network::new(address, 32));
        settings.exception_rules.networks = random_entries(&mut rng, None);
        settings.exception_rules.targets = random_entries(&mut rng, server);
        assert_reads_back(&settings);
    }
}

#[test]
fn unknown_and_old_keys_and_comments_are_gone_after_a_write() {
    let file = format!(
        "# my note\nschema_version: 1\ntheme: dark\nvpn:\n  client: openfortivpn\n  host: vpn.example.com\n  realm: corp\n  trusted_certs:\n    - {digest}\n  insecure-cert: 1\notp:\n  google_client_id: 123-abc.apps.googleusercontent.com\nconnection:\n  reconnect_after_sleep: {{ enabled: yes, min_sleep_minutes: 0 }}\n  proactive_reconnect: {{ enabled: true, jitter: 3 }}\nfuture:\n  list: [1, 2]\n",
        digest = "a".repeat(64),
    );
    let (settings, warnings) = read_back(&file);
    assert_eq!(
        warnings
            .into_iter()
            .map(|warning| warning.kind)
            .collect::<Vec<_>>(),
        [
            "theme",
            "vpn.client",
            "vpn.realm",
            "vpn.trusted_certs",
            "vpn.insecure-cert",
            "otp.google_client_id",
            "connection.reconnect_after_sleep",
            "connection.proactive_reconnect.jitter",
            "future",
        ]
        .map(|path| SettingsWarningKind::UnknownKey {
            path: path.to_owned(),
        })
    );
    let text = render(&settings);
    for gone in [
        "my note",
        "theme",
        "client",
        "realm",
        "trusted_certs",
        "insecure-cert",
        "google_client_id",
        "reconnect_after_sleep",
        "min_sleep_minutes",
        "jitter",
        "future",
    ] {
        assert!(!text.contains(gone), "{gone}");
    }
    assert_eq!(read_back(&text), (settings, Vec::new()));
}

#[test]
fn the_comments_are_the_same_for_every_os() {
    let comments = render(&FileSettings::default())
        .lines()
        .filter(|line| line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    for wording in [
        "the OS credential store (macOS Keychain, Windows Credential Manager)",
        "in the credential store per 'username@server address'",
        "VPN gateway port (e.g. 8443). 443 is the default when the file has no value.",
        "the computer asleep",
        "default gateway of the active network",
        "pin-sha256:...), used by openconnect",
    ] {
        assert!(comments.contains(wording), "{wording}");
    }
    for wording in [
        "an existing openfortivpn config",
        "network service",
        "network interface",
        "the Mac",
        "the PC",
    ] {
        assert!(!comments.contains(wording), "{wording}");
    }
}

#[test]
fn the_dtls_key_is_written_with_its_comment() {
    const COMMENT: &str = "  # When true, openconnect carries the tunnel over DTLS (UDP) if the gateway offers it; when false, over HTTPS (TLS) only.\n";
    for dtls in [false, true] {
        let mut settings = FileSettings::default();
        settings.vpn.dtls = dtls;
        let text = render(&settings);
        assert!(
            text.contains(&format!("  username: \"\"\n{COMMENT}  dtls: {dtls}\n  #")),
            "{text}"
        );
        assert_eq!(read_back(&text), (settings, Vec::new()));
    }
}
