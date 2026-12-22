#![allow(unsafe_code)]

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
pub mod windows;

#[cfg(target_os = "macos")]
pub use macos::{core_foundation, os_log, service_management, system_configuration, xpc};
#[cfg(windows)]
pub use windows::{credentials, event_log, ip_helper, pipe, process, services, shell};
