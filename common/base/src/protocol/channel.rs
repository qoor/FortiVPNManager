use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

use super::encoding::{DecodeError, decode, encode};
use super::{AppRequest, AppResponse, LogLine, RequestKind, StateChange};

const REQUEST: u8 = 1;
const PROPAGATION: u8 = 2;
const LOG: u8 = 3;

const VPN_STATE: u8 = 1;
const EXCEPTION_ROUTE_STATE: u8 = 2;
const HELPER_STOPPING: u8 = 3;

#[derive(Serialize)]
struct Outgoing<'a, B> {
    channel: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<u8>,
    body: &'a B,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Incoming<'a> {
    channel: u8,
    #[serde(default, deserialize_with = "present")]
    kind: Option<u8>,
    #[serde(borrow)]
    body: &'a RawValue,
}

/// Reads a field that is in the message as its value, so that a field holding `null` is refused
/// and not taken for a field that is not there.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// What an app sends to the Helper once the two have negotiated: a request.
pub struct AppMessage {
    pub request: AppRequest,
}

impl AppMessage {
    /// Encodes a request as the bytes that go over a connection.
    #[must_use]
    pub fn encode(request: &AppRequest) -> Vec<u8> {
        encode(&Outgoing {
            channel: REQUEST,
            kind: Some(request.kind().number()),
            body: request,
        })
    }

    /// Reads what an app sent.
    ///
    /// # Errors
    ///
    /// Returns the error when `message` is not a request.
    pub fn decode(message: &[u8]) -> Result<Self, DecodeError> {
        let incoming: Incoming = decode(message)?;
        let (REQUEST, Some(kind)) = (incoming.channel, incoming.kind) else {
            return Err(DecodeError);
        };
        let body = incoming.body.get().as_bytes();
        let request = match RequestKind::from_number(kind).ok_or(DecodeError)? {
            RequestKind::Connect => AppRequest::Connect(decode(body)?),
            RequestKind::Refresh => AppRequest::Refresh(decode(body)?),
            RequestKind::Disconnect => AppRequest::Disconnect(decode(body)?),
            RequestKind::SubmitOtp => AppRequest::SubmitOtp(decode(body)?),
            RequestKind::ListSessions => AppRequest::ListSessions(decode(body)?),
            RequestKind::ReadExceptionRules => AppRequest::ReadExceptionRules(decode(body)?),
            RequestKind::WriteExceptionRules => AppRequest::WriteExceptionRules(decode(body)?),
            RequestKind::PrepareUpdate => AppRequest::PrepareUpdate(decode(body)?),
            RequestKind::InstallUpdate => AppRequest::InstallUpdate(decode(body)?),
            RequestKind::ReadPreparedUpdate => AppRequest::ReadPreparedUpdate(decode(body)?),
            RequestKind::DiscardPreparedUpdate => AppRequest::DiscardPreparedUpdate(decode(body)?),
            RequestKind::Quit => AppRequest::Quit(decode(body)?),
        };
        Ok(Self { request })
    }
}

/// What the Helper sends to an app once the two have negotiated.
pub enum HelperMessage {
    /// The answer to a request, on the request channel.
    Response(AppResponse),
    /// A change of a state the Helper manages, on the propagation channel.
    StateChange(StateChange),
    /// A recorded line, on the log channel.
    Log(LogLine),
}

impl HelperMessage {
    /// Encodes the answer to a request as the bytes that go over a connection.
    #[must_use]
    pub fn encode_response(response: &AppResponse) -> Vec<u8> {
        encode(&Outgoing {
            channel: REQUEST,
            kind: Some(response.kind().number()),
            body: response,
        })
    }

    /// Encodes a state change as the bytes that go over a connection.
    #[must_use]
    pub fn encode_state_change(change: &StateChange) -> Vec<u8> {
        let kind = match change {
            StateChange::Vpn(_) => VPN_STATE,
            StateChange::ExceptionRoute(_) => EXCEPTION_ROUTE_STATE,
            StateChange::HelperStopping(_) => HELPER_STOPPING,
        };
        encode(&Outgoing {
            channel: PROPAGATION,
            kind: Some(kind),
            body: change,
        })
    }

    /// Encodes a recorded line as the bytes that go over a connection.
    #[must_use]
    pub fn encode_log(line: &LogLine) -> Vec<u8> {
        encode(&Outgoing {
            channel: LOG,
            kind: None,
            body: line,
        })
    }

    /// Reads what the Helper sent.
    ///
    /// # Errors
    ///
    /// Returns the error when `message` is not an answer, a state change or a recorded line whose
    /// time is within the calendar.
    pub fn decode(message: &[u8]) -> Result<Self, DecodeError> {
        let incoming: Incoming = decode(message)?;
        let body = incoming.body.get().as_bytes();
        match (incoming.channel, incoming.kind) {
            (REQUEST, Some(kind)) => {
                let response = match RequestKind::from_number(kind).ok_or(DecodeError)? {
                    RequestKind::Connect => AppResponse::Connect(decode(body)?),
                    RequestKind::Refresh => AppResponse::Refresh(decode(body)?),
                    RequestKind::Disconnect => AppResponse::Disconnect(decode(body)?),
                    RequestKind::SubmitOtp => AppResponse::SubmitOtp(decode(body)?),
                    RequestKind::ListSessions => AppResponse::ListSessions(decode(body)?),
                    RequestKind::ReadExceptionRules => {
                        AppResponse::ReadExceptionRules(decode(body)?)
                    }
                    RequestKind::WriteExceptionRules => {
                        AppResponse::WriteExceptionRules(decode(body)?)
                    }
                    RequestKind::PrepareUpdate => AppResponse::PrepareUpdate(decode(body)?),
                    RequestKind::InstallUpdate => AppResponse::InstallUpdate(decode(body)?),
                    RequestKind::ReadPreparedUpdate => {
                        AppResponse::ReadPreparedUpdate(decode(body)?)
                    }
                    RequestKind::DiscardPreparedUpdate => {
                        AppResponse::DiscardPreparedUpdate(decode(body)?)
                    }
                    RequestKind::Quit => AppResponse::Quit(decode(body)?),
                };
                Ok(Self::Response(response))
            }
            (PROPAGATION, Some(VPN_STATE)) => {
                Ok(Self::StateChange(StateChange::Vpn(decode(body)?)))
            }
            (PROPAGATION, Some(EXCEPTION_ROUTE_STATE)) => Ok(Self::StateChange(
                StateChange::ExceptionRoute(decode(body)?),
            )),
            (PROPAGATION, Some(HELPER_STOPPING)) => Ok(Self::StateChange(
                StateChange::HelperStopping(decode(body)?),
            )),
            (LOG, None) => {
                let line: LogLine = decode(body)?;
                if in_calendar(line.time) {
                    Ok(Self::Log(line))
                } else {
                    Err(DecodeError)
                }
            }
            _ => Err(DecodeError),
        }
    }
}

/// Whether `time`, in milliseconds since the start of 1970, is within the calendar.
fn in_calendar(time: u64) -> bool {
    i64::try_from(time).is_ok_and(|time| Timestamp::from_millisecond(time).is_ok())
}

#[cfg(test)]
mod tests;
