#![allow(unsafe_code)]

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
pub mod windows;

#[cfg(target_os = "macos")]
pub use macos::{connection, folders, system_log};
#[cfg(windows)]
pub use windows::{connection, folders, system_log};
