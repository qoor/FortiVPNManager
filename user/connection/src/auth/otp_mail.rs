use std::borrow::Cow;
use std::time::SystemTime;

use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use encoding_rs::Encoding;
use fvm_user_protocol::ui::Secret;

use super::gmail_api::MessageMetadata;

/// The subject marker; the code is the 6 to 8 ASCII digits after it, past any whitespace.
pub(super) const SUBJECT_MARKER: &str = "AuthCode:";
/// The Gmail labels of messages that are not a delivered OTP mail.
const EXCLUDED_LABELS: [&str; 3] = ["SPAM", "TRASH", "DRAFT"];
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// The OTP to report, and when its message arrived.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct Selection {
    pub code: Secret,
    pub arrived_at: SystemTime,
}

/// The code in a decoded subject, such as `123456` in `AuthCode: 123456`.
pub(super) fn code_in_subject(subject: &str) -> Option<&str> {
    let mut rest = subject;
    while let Some(position) = rest.find(SUBJECT_MARKER) {
        rest = &rest[position + SUBJECT_MARKER.len()..];
        let digits = rest.trim_start_matches(char::is_whitespace);
        let length = digits.bytes().take_while(u8::is_ascii_digit).count();
        if (6..=8).contains(&length) {
            return Some(&digits[..length]);
        }
    }
    None
}

/// A Subject header as Gmail hands it over, trimmed and with its encoded-words (RFC 2047) decoded.
pub(super) fn decoded_subject(raw: &str) -> String {
    decode_words(raw.trim())
}

/// The newest message, by arrival and then by ID, that has a code in its subject, arrived no
/// earlier than `earliest` and has no excluded label.
pub(super) fn select(messages: &[MessageMetadata], earliest: SystemTime) -> Option<Selection> {
    messages
        .iter()
        .filter(|message| !is_excluded(&message.label_ids))
        .filter_map(|message| {
            let arrived_at = message.internal_date.filter(|date| *date >= earliest)?;
            Some((arrived_at, message, code(message)?))
        })
        .max_by(|(arrived_at, message, _), (other_arrived_at, other, _)| {
            (arrived_at, id_order(&message.id)).cmp(&(other_arrived_at, id_order(&other.id)))
        })
        .map(|(arrived_at, _, code)| Selection { code, arrived_at })
}

/// The IDs of every message that has a code in its subject and no excluded label, stale ones
/// included, oldest first; messages without an arrival time come first.
pub(super) fn candidates(messages: &[MessageMetadata]) -> Vec<String> {
    let mut candidates: Vec<&MessageMetadata> = messages
        .iter()
        .filter(|message| !is_excluded(&message.label_ids) && code(message).is_some())
        .collect();
    candidates.sort_by(|message, other| {
        (message.internal_date, id_order(&message.id))
            .cmp(&(other.internal_date, id_order(&other.id)))
    });
    candidates
        .into_iter()
        .map(|message| message.id.clone())
        .collect()
}

/// Whether a message that has a code in its subject arrived no earlier than `earliest`, whatever
/// its labels.
pub(super) fn has_fresh_code(messages: &[MessageMetadata], earliest: SystemTime) -> bool {
    messages.iter().any(|message| {
        message.internal_date.is_some_and(|date| date >= earliest) && code(message).is_some()
    })
}

fn code(message: &MessageMetadata) -> Option<Secret> {
    let subject = decoded_subject(message.subject.as_deref()?);
    code_in_subject(&subject).map(|code| Secret::new(code.to_owned()))
}

/// Whether a message with `label_ids` is not a delivered OTP mail.
pub(super) fn is_excluded(label_ids: &[String]) -> bool {
    label_ids
        .iter()
        .any(|label| EXCLUDED_LABELS.contains(&label.as_str()))
}

/// Gmail message IDs grow over time: shorter first, then in text order.
fn id_order(id: &str) -> (usize, &str) {
    (id.len(), id)
}

/// Decodes `=?charset?B|Q?text?=` words. Whitespace between adjacent words is dropped, and
/// adjacent words in the same charset are joined before conversion, so a character split across
/// words still decodes. Malformed words and unknown charsets stay as written.
fn decode_words(text: &str) -> String {
    if !text.contains("=?") {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut output = String::new();
    let mut literal_start = 0;
    let mut pending: Option<Run> = None;
    let mut index = 0;
    while index + 1 < bytes.len() {
        let word = if bytes[index] == b'=' && bytes[index + 1] == b'?' {
            parse_word(bytes, index)
        } else {
            None
        };
        let Some(word) = word else {
            index += 1;
            continue;
        };
        let end = word.end;
        let gap = &text[literal_start..index];
        let gap_is_whitespace = gap
            .bytes()
            .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'));
        match pending.take() {
            Some(mut run) if gap_is_whitespace => {
                if run.encoding == word.encoding {
                    run.decoded.extend_from_slice(&word.decoded);
                    run.end = word.end;
                    pending = Some(run);
                } else {
                    output.push_str(&run.rendered(text));
                    pending = Some(word);
                }
            }
            run => {
                if let Some(run) = run {
                    output.push_str(&run.rendered(text));
                }
                output.push_str(gap);
                pending = Some(word);
            }
        }
        index = end;
        literal_start = end;
    }
    if let Some(run) = pending {
        output.push_str(&run.rendered(text));
    }
    output.push_str(&text[literal_start..]);
    output
}

/// One or more adjacent encoded-words in the same charset.
struct Run {
    start: usize,
    end: usize,
    encoding: &'static Encoding,
    decoded: Vec<u8>,
}

impl Run {
    /// The words as written when their bytes are not valid in the charset.
    fn rendered<'a>(&self, source: &'a str) -> Cow<'a, str> {
        match self
            .encoding
            .decode_without_bom_handling_and_without_replacement(&self.decoded)
        {
            Some(decoded) => Cow::Owned(decoded.into_owned()),
            None => Cow::Borrowed(&source[self.start..self.end]),
        }
    }
}

fn parse_word(bytes: &[u8], start: usize) -> Option<Run> {
    let mut index = start + 2;
    let charset_start = index;
    while index < bytes.len() && bytes[index] != b'?' {
        if !(0x21..=0x7E).contains(&bytes[index]) {
            return None;
        }
        index += 1;
    }
    if index >= bytes.len() || index == charset_start {
        return None;
    }
    let charset = &bytes[charset_start..index];
    index += 1;
    if index + 1 >= bytes.len() || bytes[index + 1] != b'?' {
        return None;
    }
    let method = bytes[index].to_ascii_lowercase();
    if method != b'b' && method != b'q' {
        return None;
    }
    index += 2;
    let text_start = index;
    while index + 1 < bytes.len() && !(bytes[index] == b'?' && bytes[index + 1] == b'=') {
        if !(0x21..=0x7E).contains(&bytes[index]) || bytes[index] == b'?' {
            return None;
        }
        index += 1;
    }
    if index + 1 >= bytes.len() {
        return None;
    }
    let encoded = &bytes[text_start..index];
    let encoding = encoding(charset)?;
    let decoded = if method == b'b' {
        BASE64.decode(encoded).ok()?
    } else {
        decode_q(encoded)?
    };
    Some(Run {
        start,
        end: index + 2,
        encoding,
        decoded,
    })
}

/// The encoding a MIME charset name stands for, by the WHATWG labels; CP949, a common name for
/// Korean that the labels lack, is EUC-KR, which the WHATWG defines as Windows-949. An RFC 2231
/// language suffix, such as `*ko` in `UTF-8*ko`, is left out.
fn encoding(charset: &[u8]) -> Option<&'static Encoding> {
    let charset = charset
        .iter()
        .position(|byte| *byte == b'*')
        .map_or(charset, |star| &charset[..star]);
    if charset.eq_ignore_ascii_case(b"cp949") {
        return Some(encoding_rs::EUC_KR);
    }
    Encoding::for_label_no_replacement(charset)
}

fn decode_q(text: &[u8]) -> Option<Vec<u8>> {
    let mut decoded = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        match text[index] {
            b'_' => {
                decoded.push(b' ');
                index += 1;
            }
            b'=' => {
                let high = hex_value(*text.get(index + 1)?)?;
                let low = hex_value(*text.get(index + 2)?)?;
                decoded.push((high << 4) | low);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    Some(decoded)
}

fn hex_value(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

#[cfg(test)]
mod tests;
