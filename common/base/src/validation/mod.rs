use std::net::Ipv4Addr;

use crate::constants::{MAX_RULE_ENTRIES, MIN_RULE_PREFIX_LENGTH};
use crate::protocol::{
    Ipv4Network, RequestValue, RuleList, RuleProblem, RuleRefusal, SessionSettings,
};

/// The longest host name DNS takes, in bytes (RFC 1035).
const MAX_HOST_BYTES: usize = 253;
const PIN_PREFIX: &str = "pin-sha256:";

/// What is wrong with a gateway's host.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HostProblem {
    Empty,
    /// It is longer than the 253 bytes DNS takes.
    TooLong,
    NotHostNameOrIpv4Address,
}

/// What is wrong with a text value such as a username, a password or an OTP.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextProblem {
    Empty,
    ControlCharacter,
}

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
/// other than 0, a username and a password that are not empty and hold no control character, and
/// gateway certificates written as `pin-sha256:` and the base64 of a SHA-256 hash.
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
        return Err(invalid(RequestValue::Host, host_problem_text(problem)));
    }
    if settings.port == 0 {
        return Err(invalid(RequestValue::Port, "is 0"));
    }
    if let Some(problem) = text_problem(&settings.username) {
        return Err(invalid(RequestValue::Username, text_problem_text(problem)));
    }
    if let Some(problem) = text_problem(&settings.password) {
        return Err(invalid(RequestValue::Password, text_problem_text(problem)));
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
            problem: text_problem_text(problem),
        }),
    }
}

/// What is wrong with a gateway's host, if anything: it is to be a host name or an IPv4 address of
/// at most 253 bytes.
#[must_use]
pub fn host_problem(host: &str) -> Option<HostProblem> {
    if host.is_empty() {
        Some(HostProblem::Empty)
    } else if host.len() > MAX_HOST_BYTES {
        Some(HostProblem::TooLong)
    } else if host.parse::<Ipv4Addr>().is_err() && !is_host_name(host) {
        Some(HostProblem::NotHostNameOrIpv4Address)
    } else {
        None
    }
}

/// What is wrong with the host, in English, without the host.
fn host_problem_text(problem: HostProblem) -> &'static str {
    match problem {
        HostProblem::Empty => "is empty",
        HostProblem::TooLong => "is longer than 253 bytes",
        HostProblem::NotHostNameOrIpv4Address => "is not a host name or an IPv4 address",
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

/// What is wrong with a text value, if anything: it is to be not empty and to hold no control
/// character.
#[must_use]
pub fn text_problem(text: &str) -> Option<TextProblem> {
    if text.is_empty() {
        Some(TextProblem::Empty)
    } else if text.chars().any(char::is_control) {
        Some(TextProblem::ControlCharacter)
    } else {
        None
    }
}

/// What is wrong with the text, in English, without the text.
fn text_problem_text(problem: TextProblem) -> &'static str {
    match problem {
        TextProblem::Empty => "is empty",
        TextProblem::ControlCharacter => "holds a control character",
    }
}

/// Whether `text` is a gateway certificate written as `pin-sha256:` and the standard base64 of 32
/// bytes: 43 characters, the last of which carries 2 unused zero bits, and one `=`.
#[must_use]
pub fn is_pin(text: &str) -> bool {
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
/// Returns a list with more than `MAX_RULE_ENTRIES` entries first, at the place of the first entry
/// past the limit, and otherwise the first entry that breaks a rule; the networks' before the
/// targets'.
pub fn check_exception_rules(
    networks: &[Ipv4Network],
    targets: &[Ipv4Network],
) -> Result<(), RuleRefusal> {
    let first = check_list(RuleList::Networks, networks)
        .into_iter()
        .next()
        .or_else(|| check_list(RuleList::Targets, targets).into_iter().next());
    first.map_or(Ok(()), Err)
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

/// Checks one list of the exception rules against what the rules allow, as
/// `check_exception_rules` does.
///
/// Returns every entry that breaks a rule, empty when none does: first a list with more than
/// `MAX_RULE_ENTRIES` entries, at the place of the first entry past the limit, then each of the
/// first `MAX_RULE_ENTRIES` entries that breaks a rule on its own or shares addresses with an
/// earlier entry that breaks none on its own, in the order of the list, with one problem for each.
#[must_use]
pub fn check_list(list: RuleList, entries: &[Ipv4Network]) -> Vec<RuleRefusal> {
    let refusal = |index, problem| RuleRefusal {
        list,
        index,
        problem,
    };
    let mut refusals = Vec::new();
    if entries.len() > MAX_RULE_ENTRIES {
        refusals.push(refusal(MAX_RULE_ENTRIES, RuleProblem::TooMany));
    }
    for (index, entry) in entries.iter().enumerate().take(MAX_RULE_ENTRIES) {
        if let Some(problem) = entry_problem(entry) {
            refusals.push(refusal(index, problem));
        } else if entries[..index]
            .iter()
            .any(|earlier| entry_problem(earlier).is_none() && earlier.overlaps(entry))
        {
            refusals.push(refusal(index, RuleProblem::Overlapping));
        }
    }
    refusals
}

#[cfg(test)]
mod tests;
