use fvm_common_base::protocol::encoding::decode;
use fvm_common_base::protocol::negotiation::{
    NegotiationRequest, NegotiationResponse, PROTOCOL_VERSION,
};

use super::ChannelEvent;
use crate::service::NegotiationFailure;

/// What the closing of a connection that was up means.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) enum Closing {
    /// The Helper stopped as it was asked to.
    HelperStopped,
    /// The connection was lost.
    Lost,
}

/// The protocol versions the app speaks, as it sends them first on a new connection.
pub(super) fn app_versions() -> NegotiationRequest {
    NegotiationRequest {
        min: PROTOCOL_VERSION,
        max: PROTOCOL_VERSION,
    }
}

/// Whether the negotiation succeeded, by the first thing the channel reader saw: the Helper's
/// answer, whose protocol version must be one the app speaks.
pub(super) fn negotiation(event: &ChannelEvent) -> Result<(), NegotiationFailure> {
    let ChannelEvent::MessageArrived(message) = event else {
        return Err(NegotiationFailure::Closed);
    };
    let answer: NegotiationResponse =
        decode(&message.0).map_err(|_| NegotiationFailure::Unreadable)?;
    if app_versions().includes(answer.version) {
        Ok(())
    } else {
        Err(NegotiationFailure::Version(answer.version))
    }
}

/// What the closing of a connection that was up means, by whether the Helper told before that it
/// was stopping.
pub(super) fn closing(helper_stopping: bool) -> Closing {
    if helper_stopping {
        Closing::HelperStopped
    } else {
        Closing::Lost
    }
}

#[cfg(test)]
mod tests;
