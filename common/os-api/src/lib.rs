#![allow(unsafe_code)]

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
pub mod windows;

#[cfg(target_os = "macos")]
pub use macos::{folders, installer, network, process, secrets, service, system_log, transport};
#[cfg(windows)]
pub use windows::{folders, installer, network, process, secrets, service, system_log, transport};
