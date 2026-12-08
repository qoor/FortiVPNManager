use std::fmt::Write as _;
use std::ops::RangeInclusive;

use fvm_common_base::constants::{MAX_RULE_ENTRIES, MIN_RULE_PREFIX_LENGTH};
use fvm_user_protocol::ui::TimeOfDay;

use super::rules::{
    AWAY_MINUTES, FileConnection, FileExceptionRules, FileOtp, FileSettings, FileVpn,
    MARGIN_MINUTES, MAX_CERTIFICATE_PINS, OTP_METHODS, SCHEMA_VERSION, SESSION_MAX_MINUTES,
    WEEKDAYS, entry_text,
};

/// The text of config.yaml for `settings`: every key, with the app's comments that explain them,
/// the same on both OSes. Reading the text gives `settings` back.
pub(super) fn render(settings: &FileSettings) -> String {
    format!(
        r"# FortiVPNManager configuration file
#
# - Passwords (VPN password, Gmail app password) and the Google sign-in live in the OS credential store (macOS Keychain, Windows Credential Manager), not in this file.
# - The app rewrites this file when you save in Settings and when it records a new server certificate. Comments you added and unknown keys are removed then.
# - The same file works on macOS and Windows.
# - Do not write leading zeros in numbers (0443 is an error). Write numbers and true/false without quotes.
# - This file contains the server and account details, so do not commit it to a public repository (dotfiles etc.).
# - Changes take effect from the next connection. The session max time and proactive reconnect margin are recalculated immediately, and the routes section is applied right away.
schema_version: {SCHEMA_VERSION}
{vpn}{otp}{connection}{exception_rules}",
        vpn = render_vpn(&settings.vpn),
        otp = render_otp(&settings.otp),
        connection = render_connection(&settings.connection),
        exception_rules = render_exception_rules(&settings.exception_rules),
    )
}

fn render_vpn(vpn: &FileVpn) -> String {
    let trusted_cert_pins = list(&vpn.trusted_cert_pins);
    format!(
        r"vpn:
  # VPN gateway address (host name or IPv4 address).
  host: {host}
  # VPN gateway port (e.g. 8443). 443 is the default when the file has no value.
  port: {port}
  # VPN username. The password is stored in the credential store per 'username@server address'.
  username: {username}
  # When true, openconnect carries the tunnel over DTLS (UDP) if the gateway offers it; when false, over HTTPS (TLS) only.
  dtls: {dtls}
  # Server certificate values the app trusts. It fills them in on the first connection and manages them; no need to edit by hand.
  # When the certificate changes, the app automatically adds the new value at the front (up to {MAX_CERTIFICATE_PINS} entries). A new server address or port clears them.
  # Public key pins of the certificate (pin-sha256:...), used by openconnect.
  trusted_cert_pins:{trusted_cert_pins}
",
        host = quoted(&vpn.host),
        port = vpn.port,
        username = quoted(&vpn.username),
        dtls = vpn.dtls,
    )
}

fn render_otp(otp: &FileOtp) -> String {
    let method = OTP_METHODS
        .iter()
        .find(|&&(_, method)| method == otp.method)
        .map(|&(spelling, _)| spelling)
        .expect("every method has a spelling");
    format!(
        r#"otp:
  # Gmail (Google Workspace) address that receives the OTP emails. The app password is in the credential store.
  gmail_address: {gmail_address}
  # How the app reads the OTP emails: "imap" (Gmail app password) or "gmail_api" (Gmail API with Google sign-in; falls back to IMAP when the sign-in fails and an app password is stored).
  method: {method}
"#,
        gmail_address = quoted(&otp.gmail_address),
        method = quoted(method),
    )
}

fn render_connection(connection: &FileConnection) -> String {
    let schedule = &connection.schedule;
    let days = schedule
        .days
        .iter()
        .map(|&day| {
            let &(spelling, _) = WEEKDAYS
                .iter()
                .find(|&&(_, weekday)| weekday == day)
                .expect("every day has a spelling");
            spelling
        })
        .collect::<Vec<_>>()
        .join(", ");
    let time = |time: TimeOfDay| quoted(&format!("{:02}:{:02}", time.hour, time.minute));
    format!(
        r#"connection:
  # Connect automatically when the app starts.
  auto_connect_on_launch: {auto_connect_on_launch}
  # Time until the server forcibly ends the session (minutes, {session_range}).
  session_max_minutes: {session_max_minutes}
  # When enabled is true, reconnect ahead of time, margin_minutes minutes ({margin_range}, less than session_max_minutes) before the session max time runs out.
  proactive_reconnect: {{ enabled: {proactive_enabled}, margin_minutes: {margin_minutes} }}
  # Scheduled hours. When enabled is true, connect at start ("HH:mm") on the listed days (mon, tue, wed, thu, fri, sat, sun); start must be earlier than end.
  # The end never disconnects. After it, reconnects wait while you are away (screen locked or off, or the computer asleep) and stop once you have been away for away_minutes minutes ({away_range}).
  schedule: {{ enabled: {schedule_enabled}, days: [{days}], start: {start}, end: {end}, away_minutes: {away_minutes} }}
"#,
        auto_connect_on_launch = connection.auto_connect_on_launch,
        session_range = range(SESSION_MAX_MINUTES),
        session_max_minutes = connection.session_max_minutes,
        margin_range = range(MARGIN_MINUTES),
        proactive_enabled = connection.proactive_reconnect,
        margin_minutes = connection.proactive_margin_minutes,
        away_range = range(AWAY_MINUTES),
        schedule_enabled = schedule.enabled,
        start = time(schedule.start),
        end = time(schedule.end),
        away_minutes = schedule.away_minutes,
    )
}

fn render_exception_rules(rules: &FileExceptionRules) -> String {
    let networks = list(rules.networks.iter().copied().map(entry_text));
    let bypass_vpn = list(rules.targets.iter().copied().map(entry_text));
    format!(
        r#"routes:
  # Networks where the exception rules apply (e.g. "10.20.161.0/24", /{MIN_RULE_PREFIX_LENGTH}-/32, up to {MAX_RULE_ENTRIES} entries). The rules are used only while this computer's IPv4 address is inside one of them; on any other network everything goes through the VPN. Entries must not overlap. The app never adds entries here.
  networks:{networks}
  # Exception targets: IPv4 hosts (e.g. "10.30.161.16") or networks (e.g. "10.30.170.0/24") that skip the VPN and go out directly through the default gateway of the active network (up to {MAX_RULE_ENTRIES} entries, which must not overlap). Targets on this computer's own network need no route and are skipped.
  # The app adds these routes only while it keeps the VPN up (connecting, connected, or waiting to reconnect), and removes them when the VPN is disconnected or stopped and when the app quits. The VPN server's own address can't be a target. The app never adds entries here, and routes added outside the app are left alone.
  bypass_vpn:{bypass_vpn}
"#
    )
}

fn range(range: RangeInclusive<i64>) -> String {
    format!("{}-{}", range.start(), range.end())
}

/// A block list of `values`, or `[]` when there are none.
fn list(values: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let items = values.into_iter().fold(String::new(), |mut list, value| {
        let _ = write!(list, "\n    - {}", quoted(value.as_ref()));
        list
    });
    if items.is_empty() {
        " []".to_owned()
    } else {
        items
    }
}

/// A double-quoted scalar of `value`, which holds no character that needs an escape other than
/// the quote and the backslash.
fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests;
