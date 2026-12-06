use objc2_foundation::{NSString, NSURL};
use objc2_service_management::{SMAppService, SMAppServiceStatus};

/// What the system says of a launchd property list outside an app's bundle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LegacyPlistStatus {
    NotRegistered,
    Enabled,
    /// The user turned the property list's service off.
    RequiresApproval,
    NotFound,
}

/// The status of the launchd property list at `path`, which is under `/Library/LaunchDaemons`,
/// `/Library/LaunchAgents` or a user's `Library/LaunchAgents`.
///
/// # Panics
///
/// Panics if the system gives a status its SDK does not define.
#[must_use]
pub fn legacy_plist_status(path: &str) -> LegacyPlistStatus {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    // SAFETY: the URL is a live file URL.
    match unsafe { SMAppService::statusForLegacyURL(&url) } {
        SMAppServiceStatus::NotRegistered => LegacyPlistStatus::NotRegistered,
        SMAppServiceStatus::Enabled => LegacyPlistStatus::Enabled,
        SMAppServiceStatus::RequiresApproval => LegacyPlistStatus::RequiresApproval,
        SMAppServiceStatus::NotFound => LegacyPlistStatus::NotFound,
        status => panic!(
            "the system gave the status {}, which its SDK does not define",
            status.0
        ),
    }
}

#[cfg(test)]
mod tests;
