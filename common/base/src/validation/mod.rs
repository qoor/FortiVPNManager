use std::net::Ipv4Addr;

use crate::constants::{MAX_RULE_ENTRIES, MIN_RULE_PREFIX_LENGTH};
use crate::protocol::{
    Ipv4Network, RequestValue, RuleList, RuleProblem, RuleRefusal, SessionSettings,
};

/// The longest host name DNS takes, in bytes (RFC 1035).
const MAX_HOST_BYTES: usize = 253;
const PIN_PREFIX: &str = "pin-sha256:";

/// A value of a request about a VPN session that is not valid.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InvalidValue {
    pub value: RequestValue,
    /// The entry's place in its list, counted from 0, for an entry of a list.
    pub index: Option<usize>,
    /// What is wrong with the value, in English, without the value.
    pub problem: &'static str,
}

/// Checks the values a session is opened with: the gateway's host name or IPv4 address, a port
/// other than 0, a realm of URL path characters, a username and a password that are not empty and
/// hold no control character, and gateway certificates written as `pin-sha256:` and the base64 of
/// a SHA-256 hash.
///
/// # Errors
///
/// Returns the first value that is not valid, in the order of the settings.
pub fn check_session_settings(settings: &SessionSettings) -> Result<(), InvalidValue> {
    let invalid = |value, problem| InvalidValue {
        value,
        index: None,
        problem,
    };
    if let Some(problem) = host_problem(&settings.host) {
        return Err(invalid(RequestValue::Host, problem));
    }
    if settings.port == 0 {
        return Err(invalid(RequestValue::Port, "is 0"));
    }
    if let Some(problem) = settings.realm.as_deref().and_then(realm_problem) {
        return Err(invalid(RequestValue::Realm, problem));
    }
    if let Some(problem) = text_problem(&settings.username) {
        return Err(invalid(RequestValue::Username, problem));
    }
    if let Some(problem) = text_problem(&settings.password) {
        return Err(invalid(RequestValue::Password, problem));
    }
    if let Some(index) = settings
        .certificates
        .iter()
        .position(|certificate| !is_pin(certificate))
    {
        return Err(InvalidValue {
            value: RequestValue::Certificate,
            index: Some(index),
            problem: "is not pin-sha256: and the base64 of a SHA-256 hash",
        });
    }
    Ok(())
}

/// Checks an OTP: not empty, and no control character.
///
/// # Errors
///
/// Returns the OTP as the value that is not valid.
pub fn check_otp(otp: &str) -> Result<(), InvalidValue> {
    match text_problem(otp) {
        None => Ok(()),
        Some(problem) => Err(InvalidValue {
            value: RequestValue::Otp,
            index: None,
            problem,
        }),
    }
}

fn host_problem(host: &str) -> Option<&'static str> {
    if host.is_empty() {
        Some("is empty")
    } else if host.len() > MAX_HOST_BYTES {
        Some("is longer than 253 bytes")
    } else if host.parse::<Ipv4Addr>().is_err() && !is_host_name(host) {
        Some("is not a host name or an IPv4 address")
    } else {
        None
    }
}

/// Labels of letters, digits and hyphens (RFC 1123), the last of which is not a decimal or a
/// hexadecimal number.
fn is_host_name(host: &str) -> bool {
    let labels_valid = host.split('.').all(|label| {
        (1..=63).contains(&label.len())
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    });
    if !labels_valid {
        return false;
    }
    let last = host
        .rsplit_once('.')
        .map_or(host, |(_, last)| last)
        .as_bytes();
    let decimal = last.iter().all(u8::is_ascii_digit);
    let hex = last.len() >= 2
        && last[0] == b'0'
        && last[1].eq_ignore_ascii_case(&b'x')
        && last[2..].iter().all(u8::is_ascii_hexdigit);
    !decimal && !hex
}

/// The characters a URL path holds as they are (RFC 3986 unreserved).
fn realm_problem(realm: &str) -> Option<&'static str> {
    if realm.is_empty() {
        Some("is empty")
    } else if !realm
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~'))
    {
        Some("holds a character other than letters, digits and - . _ ~")
    } else {
        None
    }
}

fn text_problem(text: &str) -> Option<&'static str> {
    if text.is_empty() {
        Some("is empty")
    } else if text.chars().any(char::is_control) {
        Some("holds a control character")
    } else {
        None
    }
}

/// `pin-sha256:` and the standard base64 of 32 bytes: 43 characters, the last of which carries 2
/// unused zero bits, and one `=`.
fn is_pin(text: &str) -> bool {
    let Some(encoded) = text.strip_prefix(PIN_PREFIX) else {
        return false;
    };
    let Some((data, padding)) = encoded.as_bytes().split_at_checked(43) else {
        return false;
    };
    padding == b"="
        && data.iter().all(|&byte| base64_value(byte).is_some())
        && base64_value(data[42]).is_some_and(|value| value.trailing_zeros() >= 2)
}

fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Checks the exception rules against what the rules allow: at most `MAX_RULE_ENTRIES` entries in
/// a list, each one a network that can be routed to, with a prefix of at least
/// `MIN_RULE_PREFIX_LENGTH` bits and no bits set after it, and sharing no address with another
/// entry of its list.
///
/// # Errors
///
/// Returns the first entry that breaks a rule, the networks' before the targets'.
pub fn check_exception_rules(
    networks: &[Ipv4Network],
    targets: &[Ipv4Network],
) -> Result<(), RuleRefusal> {
    check_list(RuleList::Networks, networks)?;
    check_list(RuleList::Targets, targets)
}

/// What is wrong with one entry of the exception rules on its own, if anything.
#[must_use]
pub fn entry_problem(entry: &Ipv4Network) -> Option<RuleProblem> {
    let first = entry.address().octets()[0];
    if entry.prefix_length() < MIN_RULE_PREFIX_LENGTH {
        Some(RuleProblem::PrefixTooShort)
    } else if first == 0 || first == 127 || first >= 224 {
        Some(RuleProblem::Unroutable)
    } else if !entry.is_clean() {
        Some(RuleProblem::HostBitsSet)
    } else {
        None
    }
}

fn check_list(list: RuleList, entries: &[Ipv4Network]) -> Result<(), RuleRefusal> {
    let refusal = |index, problem| RuleRefusal {
        list,
        index,
        problem,
    };
    if entries.len() > MAX_RULE_ENTRIES {
        return Err(refusal(MAX_RULE_ENTRIES, RuleProblem::TooMany));
    }
    for (index, entry) in entries.iter().enumerate() {
        if let Some(problem) = entry_problem(entry) {
            return Err(refusal(index, problem));
        }
        if entries[..index]
            .iter()
            .any(|earlier| earlier.overlaps(entry))
        {
            return Err(refusal(index, RuleProblem::Overlapping));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
