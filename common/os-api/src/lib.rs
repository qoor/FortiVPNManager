#![allow(unsafe_code)]

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
pub mod windows;

#[cfg(target_os = "macos")]
pub use macos::{core_foundation, os_log, secrets, system_configuration, transport};
#[cfg(windows)]
pub use windows::{event_log, ip_helper, process, secrets, transport};
