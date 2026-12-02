use std::fs::{File, OpenOptions};
use std::io;
use std::thread;

use signal_hook::consts::SIGTERM;
use signal_hook::iterator::Signals;

/// The file the running Helper holds locked.
const LOCK_FILE: &str = "/var/run/com.qoor.FortiVPNManager.Helper.lock";

/// Runs `prepare` and then `serve` as the Helper's service and calls `stop` each time launchd asks
/// the Helper to stop with SIGTERM, from the time before `prepare` starts. Nothing runs while
/// another Helper is running.
///
/// # Errors
///
/// Returns the error when another Helper is running or the lock file cannot be opened.
///
/// # Panics
///
/// Panics if the SIGTERM handler cannot be installed or its thread cannot be started.
pub fn run(
    stop: impl Fn() + Send + 'static,
    prepare: impl FnOnce() + Send + 'static,
    serve: impl FnOnce() + Send + 'static,
) -> io::Result<()> {
    let _lock = hold_lock_file()?;
    let mut signals = Signals::new([SIGTERM]).expect("the SIGTERM handler can be installed");
    thread::spawn(move || {
        for _ in signals.forever() {
            stop();
        }
    });
    prepare();
    serve();
    Ok(())
}

/// Locks the lock file. The lock is released when the file is closed or the process ends.
fn hold_lock_file() -> io::Result<File> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(LOCK_FILE)?;
    file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => {
            io::Error::new(io::ErrorKind::ResourceBusy, "another Helper is running")
        }
        std::fs::TryLockError::Error(error) => error,
    })?;
    Ok(file)
}
