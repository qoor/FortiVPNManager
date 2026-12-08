use std::str;

use fvm_common_base::validation::is_pin;
use fvm_user_protocol::ui::Secret;

use crate::config::migration::ExistingClientSettings;

/// The port openfortivpn uses when the file sets none.
const DEFAULT_PORT: u16 = 443;

/// Takes the values the app uses from the bytes of an openfortivpn config file read at `source`,
/// as openfortivpn reads them: the host, the port, the username, the password and the
/// `trusted-cert` values written as `pin-sha256:`. A later line overrides an earlier one, and an
/// empty value clears the value. Every other key, and a key with a value the app cannot use, is
/// named as ignored.
pub(super) fn parse(source: String, bytes: &[u8]) -> ExistingClientSettings {
    let mut settings = ExistingClientSettings {
        source,
        host: None,
        port: DEFAULT_PORT,
        username: None,
        password: None,
        certificate_pins: Vec::new(),
        ignored_keys: Vec::new(),
    };
    let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    for line in lines(body) {
        let content = trimmed(line);
        if content.is_empty() || content[0] == b'#' {
            continue;
        }
        let Some((key, value)) = split(line) else {
            continue;
        };
        let Some(key) = str::from_utf8(key).ok().filter(|key| !key.is_empty()) else {
            continue;
        };
        if !take(&mut settings, key, value) {
            push_once(&mut settings.ignored_keys, key.to_owned());
        }
    }
    settings
}

/// Puts `value` into `settings` as the value of `key`. False when the app does not take `key`, or
/// cannot use `value`: not UTF-8, with a character `is_unusable` names, a port openfortivpn
/// refuses, or a `trusted-cert` other than a pin.
fn take(settings: &mut ExistingClientSettings, key: &str, value: &[u8]) -> bool {
    let Some(text) = str::from_utf8(value)
        .ok()
        .filter(|text| !text.chars().any(is_unusable))
    else {
        return false;
    };
    let text = (!text.is_empty()).then(|| text.to_owned());
    match key {
        "host" => settings.host = text,
        "username" => settings.username = text,
        "password" => settings.password = text.map(Secret::new),
        "port" => match strtol_port(value) {
            Some(port) => settings.port = port,
            None => return false,
        },
        "trusted-cert" => match text {
            Some(pin) if is_pin(&pin) => push_once(&mut settings.certificate_pins, pin),
            _ => return false,
        },
        _ => return false,
    }
    true
}

/// Whether `c` cannot be part of a value the app takes: a control character other than a tab, a
/// Unicode line or paragraph separator, or a BOM.
fn is_unusable(c: char) -> bool {
    c != '\t' && (c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{FEFF}'))
}

fn push_once(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// The lines `getline()` returns, without their LF; a final LF starts no new line.
fn lines(bytes: &[u8]) -> Vec<&[u8]> {
    let mut lines: Vec<&[u8]> = bytes.split(|byte| *byte == b'\n').collect();
    if lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines
}

/// Whether `byte` is a space for the C locale's `isspace()`: SP, HT, LF, VT, FF or CR.
fn is_space(byte: u8) -> bool {
    byte == b' ' || (0x09..=0x0D).contains(&byte)
}

fn trimmed(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|byte| !is_space(*byte))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| !is_space(*byte))
        .map_or(start, |last| last + 1);
    &bytes[start..end]
}

/// The key and the value of `line`, split at its first `=` and trimmed. None without a `=`.
fn split(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let equals = line.iter().position(|byte| *byte == b'=')?;
    Some((trimmed(&line[..equals]), trimmed(&line[equals + 1..])))
}

/// The port of `value` as `strtol(value, NULL, 0)` and `load_config()`'s 1 to 65535 check take it:
/// decimal, `0x` hex or octal with a leading zero, an optional sign, read up to the first character
/// that is not a digit (`8443 # x` is 8443). None when openfortivpn refuses the port.
fn strtol_port(value: &[u8]) -> Option<u16> {
    let mut rest = &value[value.iter().take_while(|byte| is_space(**byte)).count()..];
    let mut negative = false;
    if let [sign @ (b'+' | b'-'), tail @ ..] = rest {
        negative = *sign == b'-';
        rest = tail;
    }
    let base = match rest {
        [b'0', b'x' | b'X', digit, ..] if char::from(*digit).is_ascii_hexdigit() => {
            rest = &rest[2..];
            16
        }
        [b'0', ..] => 8,
        _ => 10,
    };
    let digits: Vec<u32> = rest
        .iter()
        .map_while(|byte| char::from(*byte).to_digit(base))
        .collect();
    if digits.is_empty() {
        return None;
    }
    let magnitude = digits
        .iter()
        .fold(0u32, |value, digit| (value * base + digit).min(65_536));
    if negative || magnitude == 0 {
        return None;
    }
    u16::try_from(magnitude).ok()
}

#[cfg(test)]
mod tests;
