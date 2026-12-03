use crate::lifecycle::ServiceState;

/// launchd is not told the service's state.
pub(super) fn report_state(_state: ServiceState) {}
