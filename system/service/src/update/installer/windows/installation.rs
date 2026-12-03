use std::io;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// The extension of the OS's installers.
pub(super) const INSTALLER_EXTENSION: &str = "msi";

const MSIEXEC: &str = r"C:\Windows\System32\msiexec.exe";

/// The OS's installer program at work on an update.
pub struct Installation(Child);

/// Starts the OS's installer program on `installer`, with its log in `update.log` in `records`.
pub(super) fn start_installer(installer: &Path, records: &Path) -> io::Result<Installation> {
    Command::new(MSIEXEC)
        .raw_arg(format!(
            r#"/i "{}" /qn /norestart /l*v "{}""#,
            installer.display(),
            records.join("update.log").display()
        ))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(Installation)
}

/// The process number an app waits for to see the installation end.
pub(super) fn installer_process(installation: &Installation) -> u32 {
    installation.0.id()
}

/// Waits until the installer program ended. Answers the program's exit code.
///
/// # Panics
///
/// Panics if the program ended without an exit code, which a process on Windows does not.
pub(super) fn wait_for_installation(mut installation: Installation) -> io::Result<Option<i32>> {
    let code = installation
        .0
        .wait()?
        .code()
        .expect("a process on Windows ends with an exit code");
    Ok(Some(code))
}
