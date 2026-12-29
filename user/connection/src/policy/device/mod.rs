#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::io;

use super::OsEvent;

/// What the connection policy manager asks of the OS to follow the use of the device.
pub(super) trait Device {
    /// A watch on the use of the device, while it runs.
    type Watch: Send;

    /// Starts watching the use of the device: `notify` is called each time the screen is locked or
    /// unlocked, the displays go off or on, and the device goes to sleep or wakes up, on a thread
    /// that is not the caller's. The device is taken as in use until then.
    ///
    /// # Errors
    ///
    /// Returns the error when the use of the device cannot be watched.
    fn start_watch(notify: impl Fn(OsEvent) + Send + Sync + 'static) -> io::Result<Self::Watch>;

    /// Stops watching. A call of `notify` that started may still run.
    fn stop_watch(watch: Self::Watch);
}
