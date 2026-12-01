use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use nix::libc;

/// The extension of the OS's installers.
pub const INSTALLER_EXTENSION: &str = "pkg";

/// Runs the installer, then writes its result as `{"installID":<install>,"exitCode":<code>}`:
/// under another name first, then in place, so that the result is whole once it is there.
const RUNNER: &str = r#"/usr/sbin/installer -pkg "$1" -target /
code=$?
printf '{"installID":%s,"exitCode":%s}' "$2" "$code" > "$3.tmp" && /bin/mv -f "$3.tmp" "$3"
"#;

/// The OS's installer program at work on an update.
pub struct Installation(Child);

/// Opens a file an app named, for reading, without waiting for a writer when the file is a FIFO.
///
/// # Errors
///
/// Returns the error when the file cannot be opened.
pub fn open_source(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
}

/// Starts the OS's installer program on `installer`. When the program ends, its result is written
/// to `<install>.result` in `records`, even when the Helper has ended by then.
///
/// # Errors
///
/// Returns the error when the program cannot be started.
pub fn start_installation(
    installer: &Path,
    records: &Path,
    install: u64,
) -> io::Result<Installation> {
    let result = records.join(format!("{install}.result"));
    Command::new("/bin/sh")
        .arg("-c")
        .arg(RUNNER)
        .arg("sh")
        .arg(installer)
        .arg(install.to_string())
        .arg(result)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(Installation)
}

impl Installation {
    /// The process number an app waits for to see the installation end; none when the app sees it
    /// by the result.
    #[must_use]
    pub fn process(&self) -> Option<u32> {
        None
    }

    /// Waits until the installation ended and its result was written. The program that ran the
    /// installer writes the result; the Helper does not see the installer's exit code.
    ///
    /// # Errors
    ///
    /// Returns the error when the end cannot be waited for, or the result was not written.
    pub fn wait(mut self) -> io::Result<Option<i32>> {
        let status = self.0.wait()?;
        if !status.success() {
            return Err(io::Error::other(format!(
                "the program that writes the result failed: {status}"
            )));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
