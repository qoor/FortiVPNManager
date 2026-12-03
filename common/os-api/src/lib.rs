#![allow(unsafe_code)]

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
pub mod windows;

#[cfg(target_os = "macos")]
pub use macos::{folders, network, secrets, system_log, transport};
#[cfg(windows)]
pub use windows::{folders, network, process, secrets, system_log, transport};
