use std::fs;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// The extension of the OS's installers.
pub(super) const INSTALLER_EXTENSION: &str = "msi";

const MSIEXEC: &str = r"C:\Windows\System32\msiexec.exe";

/// The OS's installer program at work on an update.
pub struct Installation {
    child: Child,
    install: u64,
    result: PathBuf,
}

/// Starts the OS's installer program on `installer`, with its log in `update.log` in `records`.
/// When the Helper sees the program end, its result is written to `<install>.result` in `records`.
pub(super) fn start_installer(
    installer: &Path,
    records: &Path,
    install: u64,
) -> io::Result<Installation> {
    let child = Command::new(MSIEXEC)
        .raw_arg(format!(
            r#"/i "{}" /qn /norestart /l*v "{}""#,
            installer.display(),
            records.join("update.log").display()
        ))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(Installation {
        child,
        install,
        result: records.join(format!("{install}.result")),
    })
}

/// The process number an app waits for to see the installation end.
pub(super) fn installer_process(installation: &Installation) -> u32 {
    installation.child.id()
}

/// Waits until the installer program ended, then writes its result as
/// `{"installID":<install>,"exitCode":<code>}`: under another name first, then in place, so
/// that the result is whole once it is there. Answers the program's exit code.
///
/// # Panics
///
/// Panics if the program ended without an exit code, which a process on Windows does not.
pub(super) fn wait_for_installation(mut installation: Installation) -> io::Result<Option<i32>> {
    let code = installation
        .child
        .wait()?
        .code()
        .expect("a process on Windows ends with an exit code");
    let written = format!(
        r#"{{"installID":{},"exitCode":{code}}}"#,
        installation.install
    );
    let mut draft = installation.result.clone().into_os_string();
    draft.push(".tmp");
    fs::write(&draft, written)
        .and_then(|()| fs::rename(&draft, &installation.result))
        .map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "the result {} cannot be written: {error}",
                    installation.result.display()
                ),
            )
        })?;
    Ok(Some(code))
}
