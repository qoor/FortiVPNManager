#![allow(unsafe_code)]

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
pub mod windows;

#[cfg(target_os = "macos")]
pub use macos::{network, os_log, secrets, transport};
#[cfg(windows)]
pub use windows::{event_log, network, process, secrets, transport};
