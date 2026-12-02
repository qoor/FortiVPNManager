//! The frame a message goes in over a connection that carries bytes: its length in 4 bytes,
//! big-endian, then the message.

/// The message with its length before it.
///
/// # Panics
///
/// Panics if the message is 4 GiB or longer.
#[must_use]
pub fn frame(message: &[u8]) -> Vec<u8> {
    let length = u32::try_from(message.len()).expect("a message is shorter than 4 GiB");
    let mut frame = Vec::with_capacity(4 + message.len());
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(message);
    frame
}

/// Takes bytes in any pieces and gives back the messages of the frames they make up.
#[derive(Default)]
pub struct FrameParser {
    buffer: Vec<u8>,
}

/// A frame whose message is longer than the connection takes.
#[derive(Debug, PartialEq, Eq)]
pub struct FrameTooLong;

impl FrameParser {
    /// Adds bytes that arrived after those added before.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// The message of the next whole frame, or none until all of it has arrived.
    ///
    /// # Errors
    ///
    /// Returns the error when the next frame's message is longer than `max_message_bytes`.
    pub fn next_message(
        &mut self,
        max_message_bytes: usize,
    ) -> Result<Option<Vec<u8>>, FrameTooLong> {
        let Some(length) = self.buffer.first_chunk::<4>() else {
            return Ok(None);
        };
        let length = usize::try_from(u32::from_be_bytes(*length)).map_err(|_| FrameTooLong)?;
        if length > max_message_bytes {
            return Err(FrameTooLong);
        }
        if self.buffer.len() < 4 + length {
            return Ok(None);
        }
        let message = self.buffer[4..4 + length].to_vec();
        self.buffer.drain(..4 + length);
        Ok(Some(message))
    }
}

#[cfg(test)]
mod tests;
