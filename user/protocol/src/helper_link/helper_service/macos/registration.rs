use fvm_common_os_api::service_management::{LegacyPlistStatus, legacy_plist_status};

use crate::service::HelperServiceFailure;

/// Where the installer puts the Helper's launchd property list.
const HELPER_PLIST: &str = "/Library/LaunchDaemons/com.qoor.FortiVPNManager.Helper.plist";

/// Checks that the Helper's launchd service is on. The installer registers it and launchd runs
/// it, so the app starts nothing.
pub(super) fn run_service() -> Result<(), HelperServiceFailure> {
    outcome(legacy_plist_status(HELPER_PLIST))
}

/// What the status of the Helper's property list means for the Helper: it runs when the property
/// list is enabled. One that is not there, or that launchd does not have, is not installed.
fn outcome(status: LegacyPlistStatus) -> Result<(), HelperServiceFailure> {
    match status {
        LegacyPlistStatus::Enabled => Ok(()),
        LegacyPlistStatus::NotRegistered | LegacyPlistStatus::NotFound => {
            Err(HelperServiceFailure::NotInstalled)
        }
        LegacyPlistStatus::RequiresApproval => Err(HelperServiceFailure::Disabled),
    }
}

#[cfg(test)]
mod tests;
