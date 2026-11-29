use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The protocol version the messages of this build are defined for. The Helper speaks this version,
/// and it is the highest one the app can speak.
pub const PROTOCOL_VERSION: u32 = 1;

/// What the app sends first on a new connection: the protocol versions it can speak.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NegotiationRequest {
    pub min: u32,
    pub max: u32,
}

impl NegotiationRequest {
    /// Whether the app that sent this request can speak `version`. A request whose `min` is above
    /// its `max` includes no version.
    #[must_use]
    pub fn includes(&self, version: u32) -> bool {
        self.min <= version && version <= self.max
    }
}

/// The Helper's answer to a request that includes its version: the protocol version the connection
/// uses from then on, and the Helper's own version for display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NegotiationResponse {
    pub version: u32,
    pub helper_version: String,
}

/// A message that could not be read. It says nothing about the message, whose content may be secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeError;

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the message does not have the expected form")
    }
}

impl std::error::Error for DecodeError {}

/// Encodes a message as the bytes that go over a connection.
///
/// # Panics
///
/// Panics if `message` cannot be written as JSON, which no message of the protocol does.
#[must_use]
pub fn encode(message: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(message).expect("a protocol message encodes as JSON")
}

/// Reads a message from the bytes that came over a connection.
///
/// # Errors
///
/// Returns the error when `bytes` are not a message of the type asked for.
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, DecodeError> {
    serde_json::from_slice(bytes).map_err(|_| DecodeError)
}

#[cfg(test)]
mod tests;
