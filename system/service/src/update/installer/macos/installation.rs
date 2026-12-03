use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// The extension of the OS's installers.
pub(super) const INSTALLER_EXTENSION: &str = "pkg";

/// Runs the installer, then writes its result as `{"installID":<install>,"exitCode":<code>}`:
/// under another name first, then in place, so that the result is whole once it is there.
const RUNNER: &str = r#"/usr/sbin/installer -pkg "$1" -target /
code=$?
printf '{"installID":%s,"exitCode":%s}' "$2" "$code" > "$3.tmp" && /bin/mv -f "$3.tmp" "$3"
"#;

/// The OS's installer program at work on an update.
pub struct Installation(Child);

/// Starts the OS's installer program on `installer`. When the program ends, its result is written
/// to `<install>.result` in `records`, even when the Helper has ended by then.
pub(super) fn start_installer(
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

/// The process number an app waits for to see the installation end; none when the app sees it
/// by the result.
pub(super) fn installer_process(_installation: &Installation) -> Option<u32> {
    None
}

/// Waits until the installation ended and its result was written. The program that ran the
/// installer writes the result; the Helper does not see the installer's exit code.
pub(super) fn wait_for_installation(mut installation: Installation) -> io::Result<Option<i32>> {
    let status = installation.0.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "the program that writes the result failed: {status}"
        )));
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
