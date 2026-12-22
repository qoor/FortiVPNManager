use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jiff::fmt::rfc2822::{DateTimeParser, DateTimePrinter};
use serde::Deserialize;
use serde::de::DeserializeOwned;

const BASE_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/";
/// The 403 reasons that mean a rate limit rather than a refusal.
const RATE_LIMIT_REASONS: [&str; 2] = ["rateLimitExceeded", "userRateLimitExceeded"];

#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) enum Method {
    Get,
    Post,
}

/// A Gmail API call without a body, to send with the access token as a bearer token.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct Request {
    pub method: Method,
    pub url: String,
    pub query: Vec<(&'static str, String)>,
}

/// `users.getProfile`: the signed-in address and the mailbox's current history ID.
pub(super) fn profile() -> Request {
    Request {
        method: Method::Get,
        url: format!("{BASE_URL}profile"),
        query: Vec::new(),
    }
}

/// `users.history.list`: one page of the messages added after `start_history_id`.
pub(super) fn history(start_history_id: &str, page_token: Option<&str>) -> Request {
    let mut query = vec![
        ("startHistoryId", start_history_id.to_owned()),
        ("historyTypes", "messageAdded".to_owned()),
    ];
    query.extend(page_token.map(|token| ("pageToken", token.to_owned())));
    Request {
        method: Method::Get,
        url: format!("{BASE_URL}history"),
        query,
    }
}

/// `users.messages.get` with the labels, the arrival time and the Subject header only.
pub(super) fn message_metadata(id: &str) -> Request {
    Request {
        method: Method::Get,
        url: format!("{BASE_URL}messages/{id}"),
        query: vec![
            ("format", "metadata".to_owned()),
            ("metadataHeaders", "Subject".to_owned()),
        ],
    }
}

/// `users.messages.trash`: moves the message to the trash.
pub(super) fn trash(id: &str) -> Request {
    Request {
        method: Method::Post,
        url: format!("{BASE_URL}messages/{id}/trash"),
        query: Vec::new(),
    }
}

/// `users.messages.list`: one page of the spam messages with `AuthCode` in the subject that
/// arrived from the second `after` falls in.
pub(super) fn spam_search(after: SystemTime, page_token: Option<&str>) -> Request {
    let seconds = after
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut query = vec![
        ("q", format!("in:spam subject:AuthCode after:{seconds}")),
        ("includeSpamTrash", "true".to_owned()),
    ];
    query.extend(page_token.map(|token| ("pageToken", token.to_owned())));
    Request {
        method: Method::Get,
        url: format!("{BASE_URL}messages"),
        query,
    }
}

/// How a Gmail API call failed.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) enum ApiError {
    /// 401: the access token is missing, expired or revoked.
    Unauthorized,
    /// 429, or 403 for a rate limit.
    RateLimited { description: String },
    /// Any other 403, such as missing permissions or the Gmail API being off.
    Refused { reason: String, description: String },
    /// Any other status that is not a success.
    Failed { status: u16, description: String },
    /// A success whose body is not the expected answer.
    Unreadable { status: u16 },
}

/// `users.getProfile`.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct Profile {
    pub email_address: String,
    /// Listing history from here reports only later changes.
    pub history_id: String,
}

/// A message as history names it.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct MessageRef {
    pub id: String,
    pub label_ids: Vec<String>,
}

/// One page of `users.history.list`.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct HistoryPage {
    /// The added messages in history order.
    pub added: Vec<MessageRef>,
    /// The mailbox's current history ID.
    pub history_id: Option<String>,
    pub next_page_token: Option<String>,
}

/// One page of `users.messages.list`.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct MessageList {
    pub ids: Vec<String>,
    pub next_page_token: Option<String>,
}

/// `users.messages.get` with the metadata format.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct MessageMetadata {
    pub id: String,
    pub label_ids: Vec<String>,
    /// When Gmail received the message, to the millisecond.
    pub internal_date: Option<SystemTime>,
    /// The Subject header as Gmail hands it over, encoded-words included.
    pub subject: Option<String>,
}

/// A message or history ID: ASCII letters and digits, so it is safe in a URL path.
#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Id(String);

impl TryFrom<String> for Id {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            Ok(Self(value))
        } else {
            Err("not a Gmail ID")
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireMessageRef {
    id: Id,
    #[serde(default)]
    label_ids: Vec<String>,
}

/// Reads the answer to `profile`.
pub(super) fn profile_response(status: u16, body: &[u8]) -> Result<Profile, ApiError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Wire {
        email_address: String,
        history_id: Id,
    }

    let wire: Wire = read(status, body)?;
    Ok(Profile {
        email_address: wire.email_address,
        history_id: wire.history_id.0,
    })
}

/// Reads one page of the answer to `history`.
pub(super) fn history_response(status: u16, body: &[u8]) -> Result<HistoryPage, ApiError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Wire {
        #[serde(default)]
        history: Vec<Record>,
        history_id: Option<Id>,
        next_page_token: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Record {
        #[serde(default)]
        messages_added: Vec<Added>,
    }
    #[derive(Deserialize)]
    struct Added {
        message: WireMessageRef,
    }

    let wire: Wire = read(status, body)?;
    Ok(HistoryPage {
        added: wire
            .history
            .into_iter()
            .flat_map(|record| record.messages_added)
            .map(|Added { message }| MessageRef {
                id: message.id.0,
                label_ids: message.label_ids,
            })
            .collect(),
        history_id: wire.history_id.map(|id| id.0),
        next_page_token: wire.next_page_token,
    })
}

/// Reads one page of the answer to `spam_search`.
pub(super) fn message_list_response(status: u16, body: &[u8]) -> Result<MessageList, ApiError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Wire {
        #[serde(default)]
        messages: Vec<Listed>,
        next_page_token: Option<String>,
    }
    #[derive(Deserialize)]
    struct Listed {
        id: Id,
    }

    let wire: Wire = read(status, body)?;
    Ok(MessageList {
        ids: wire
            .messages
            .into_iter()
            .map(|message| message.id.0)
            .collect(),
        next_page_token: wire.next_page_token,
    })
}

/// Reads the answer to `message_metadata`.
pub(super) fn message_metadata_response(
    status: u16,
    body: &[u8],
) -> Result<MessageMetadata, ApiError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Wire {
        id: Id,
        #[serde(default)]
        label_ids: Vec<String>,
        internal_date: Option<String>,
        #[serde(default)]
        payload: Payload,
    }
    #[derive(Deserialize, Default)]
    struct Payload {
        #[serde(default)]
        headers: Vec<Header>,
    }
    #[derive(Deserialize)]
    struct Header {
        name: String,
        value: String,
    }

    let wire: Wire = read(status, body)?;
    let internal_date = wire
        .internal_date
        .map(|text| internal_date(&text).ok_or(ApiError::Unreadable { status }))
        .transpose()?;
    Ok(MessageMetadata {
        id: wire.id.0,
        label_ids: wire.label_ids,
        internal_date,
        subject: wire
            .payload
            .headers
            .into_iter()
            .find(|header| header.name.eq_ignore_ascii_case("Subject"))
            .map(|header| header.value),
    })
}

/// Reads the answer to `trash`.
pub(super) fn trash_response(status: u16, body: &[u8]) -> Result<(), ApiError> {
    if is_success(status) {
        Ok(())
    } else {
        Err(error(status, body))
    }
}

/// The time an HTTP `Date` header gives, in the IMF-fixdate form only, such as
/// `Fri, 11 Dec 2026 11:11:17 GMT`.
pub(super) fn http_date(value: &str) -> Option<SystemTime> {
    let timestamp = DateTimeParser::new().parse_timestamp(value).ok()?;
    let fixdate = DateTimePrinter::new()
        .timestamp_to_rfc9110_string(&timestamp)
        .ok()?;
    (fixdate == value).then(|| SystemTime::from(timestamp))
}

fn is_success(status: u16) -> bool {
    (200..300).contains(&status)
}

fn read<T: DeserializeOwned>(status: u16, body: &[u8]) -> Result<T, ApiError> {
    if !is_success(status) {
        return Err(error(status, body));
    }
    serde_json::from_slice(body).map_err(|_| ApiError::Unreadable { status })
}

/// The failure a status that is not a success stands for, with Google's reason and message.
fn error(status: u16, body: &[u8]) -> ApiError {
    #[derive(Deserialize)]
    struct Body {
        error: Detail,
    }
    #[derive(Deserialize, Default)]
    struct Detail {
        #[serde(default)]
        message: String,
        status: Option<String>,
        #[serde(default)]
        errors: Vec<Reason>,
        #[serde(default)]
        details: Vec<Reason>,
    }
    #[derive(Deserialize)]
    struct Reason {
        reason: Option<String>,
    }

    let detail = serde_json::from_slice::<Body>(body).map_or_default(|body| body.error);
    match status {
        401 => ApiError::Unauthorized,
        429 => ApiError::RateLimited {
            description: detail.message,
        },
        403 => {
            let reason = detail
                .errors
                .into_iter()
                .chain(detail.details)
                .filter_map(|item| item.reason)
                .chain(detail.status)
                .find(|reason| !reason.is_empty())
                .unwrap_or_default();
            if RATE_LIMIT_REASONS.contains(&reason.as_str()) {
                ApiError::RateLimited {
                    description: detail.message,
                }
            } else {
                ApiError::Refused {
                    reason,
                    description: detail.message,
                }
            }
        }
        _ => ApiError::Failed {
            status,
            description: detail.message,
        },
    }
}

/// Milliseconds since 1970, written in decimal.
fn internal_date(text: &str) -> Option<SystemTime> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let milliseconds = text.parse().ok()?;
    UNIX_EPOCH.checked_add(Duration::from_millis(milliseconds))
}

#[cfg(test)]
mod tests;
