/// The name of the place the apps connect to the Helper at: a Mach service on macOS, a named pipe on
/// Windows.
pub const HELPER_CONNECTION_NAME: &str = "com.qoor.FortiVPNManager.Helper";

/// The name of the Helper's service on Windows, which the installer registers.
pub const HELPER_SERVICE_NAME: &str = "FortiVPNManagerHelper";

/// The longest message a connection between an app and the Helper takes, in bytes.
pub const MAX_MESSAGE_BYTES: usize = 1 << 20;

/// The version of the product this build is of.
pub const VERSION: &str = include_str!("../../../../VERSION").trim_ascii();

/// The most entries one list of the exception rules may hold.
pub const MAX_RULE_ENTRIES: usize = 100;

/// The shortest prefix an entry of the exception rules may have, in bits.
pub const MIN_RULE_PREFIX_LENGTH: u8 = 8;

#[cfg(test)]
mod tests;
