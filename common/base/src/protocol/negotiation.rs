use serde::{Deserialize, Serialize};

/// The protocol version the messages of this build are defined for. The Helper speaks this version,
/// and it is the highest one the app can speak.
pub const PROTOCOL_VERSION: u32 = 1;

/// What the app sends first on a new connection: the protocol versions it can speak.
#[derive(Serialize, Deserialize)]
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
#[derive(Serialize, Deserialize)]
pub struct NegotiationResponse {
    pub version: u32,
    pub helper_version: String,
}

#[cfg(test)]
mod tests;
