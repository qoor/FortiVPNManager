use std::fmt;

use serde::{Deserialize, Serialize};

/// A message that could not be read. It says nothing about the message, whose content may be
/// secret.
#[derive(Debug)]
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

/// Reads a message from the bytes that came over a connection. A message is a JSON object, which
/// has every value under its name.
///
/// # Errors
///
/// Returns the error when `bytes` are not a JSON object, or not a message of the type asked for.
pub fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, DecodeError> {
    let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
    if first != Some(&b'{') {
        return Err(DecodeError);
    }
    serde_json::from_slice(bytes).map_err(|_| DecodeError)
}

#[cfg(test)]
mod tests;
