/// The name of the place the apps connect to the Helper at: a Mach service on macOS, a named pipe on
/// Windows.
pub const HELPER_CONNECTION_NAME: &str = "com.qoor.FortiVPNManager.Helper";

/// The longest message a connection between an app and the Helper takes, in bytes.
pub const MAX_MESSAGE_BYTES: usize = 1 << 20;

/// The version of the product this build is of.
pub const VERSION: &str = include_str!("../../../../VERSION").trim_ascii();

#[cfg(test)]
mod tests;
