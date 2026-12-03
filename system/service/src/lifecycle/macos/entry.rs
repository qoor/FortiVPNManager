use std::fs::{File, OpenOptions, TryLockError};
use std::io;

/// The file the running Helper holds locked.
const LOCK_FILE: &str = "/var/run/com.qoor.FortiVPNManager.Helper.lock";

/// Runs `serve` while the Helper holds the lock file locked. Nothing runs while another Helper is
/// running.
pub(super) fn enter_service(serve: impl FnOnce()) -> io::Result<()> {
    let _lock = hold_lock_file()?;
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
        TryLockError::WouldBlock => {
            io::Error::new(io::ErrorKind::ResourceBusy, "another Helper is running")
        }
        TryLockError::Error(error) => error,
    })?;
    Ok(file)
}
