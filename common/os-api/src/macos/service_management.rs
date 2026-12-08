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

/// What the system says of the app's own service, which opens the app at login.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MainAppStatus {
    NotRegistered,
    Enabled,
    /// The service is registered, and the user has yet to allow it in the system settings.
    RequiresApproval,
    NotFound,
}

/// The error the system gives when it does not take a change to a service.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ServiceError {
    /// The error's code in its domain.
    pub code: isize,
    /// The system's description of the error, in the user's language.
    pub description: String,
}

/// The status of the app's own service, which opens the app at login.
///
/// # Panics
///
/// Panics if the system gives a status its SDK does not define.
#[must_use]
pub fn main_app_status() -> MainAppStatus {
    // SAFETY: neither method takes an input, and the service lives through the call.
    match unsafe { SMAppService::mainAppService().status() } {
        SMAppServiceStatus::NotRegistered => MainAppStatus::NotRegistered,
        SMAppServiceStatus::Enabled => MainAppStatus::Enabled,
        SMAppServiceStatus::RequiresApproval => MainAppStatus::RequiresApproval,
        SMAppServiceStatus::NotFound => MainAppStatus::NotFound,
        status => panic!(
            "the system gave the status {}, which its SDK does not define",
            status.0
        ),
    }
}

/// Registers the app's own service, so the system opens the app at login.
///
/// # Errors
///
/// Returns the error the system gives when it does not register the service, as when the service
/// is registered already.
pub fn register_main_app() -> Result<(), ServiceError> {
    // SAFETY: neither method takes an input, and the service lives through the call.
    unsafe { SMAppService::mainAppService().registerAndReturnError() }.map_err(|error| {
        ServiceError {
            code: error.code(),
            description: error.localizedDescription().to_string(),
        }
    })
}

/// Unregisters the app's own service, so the system stops opening the app at login.
///
/// # Errors
///
/// Returns the error the system gives when it does not unregister the service, as when the
/// service is not registered.
pub fn unregister_main_app() -> Result<(), ServiceError> {
    // SAFETY: neither method takes an input, and the service lives through the call.
    unsafe { SMAppService::mainAppService().unregisterAndReturnError() }.map_err(|error| {
        ServiceError {
            code: error.code(),
            description: error.localizedDescription().to_string(),
        }
    })
}

#[cfg(test)]
mod tests;
