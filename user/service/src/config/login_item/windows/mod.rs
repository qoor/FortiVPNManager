use std::env;
use std::fs;
use std::path::PathBuf;

use fvm_user_protocol::ui::{OpenAtLogin, OsError};
use windows_registry::{CURRENT_USER, Type};

use super::LoginItem;
use crate::config::ConfigManager;

/// The key of the current user whose values Windows runs at sign-in.
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// The key of the current user where Windows keeps whether each value of `RUN` is allowed to run.
const STARTUP_APPROVED: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// The name of the app's value in `RUN` and in `STARTUP_APPROVED`, and of its folder under
/// `%ProgramFiles%`.
const APP_NAME: &str = "FortiVPNManager";

/// The code of a registry call on a key or value that is not there: `ERROR_FILE_NOT_FOUND` as an
/// HRESULT.
const NOT_FOUND: u32 = 0x8007_0002;

impl LoginItem for ConfigManager {
    fn is_installed_copy() -> bool {
        let programs =
            env::var_os("ProgramFiles").expect("the system says where programs are installed");
        let install_folder = fs::canonicalize(PathBuf::from(programs).join(APP_NAME));
        let executable = env::current_exe().and_then(fs::canonicalize);
        match (install_folder, executable) {
            (Ok(folder), Ok(executable)) => executable.parent() == Some(folder.as_path()),
            _ => false,
        }
    }

    fn turn_on_open_at_login() -> Result<(), OsError> {
        let executable = env::current_exe().map_err(|error| OsError {
            code: error.raw_os_error().map(i64::from),
            text: error.to_string(),
        })?;
        CURRENT_USER
            .create(RUN)
            .and_then(|key| key.set_string(APP_NAME, format!("\"{}\"", executable.display())))
            .and_then(|()| remove_value(STARTUP_APPROVED))
            .map_err(|error| OsError {
                code: Some(i64::from(error.code().0)),
                text: error.message(),
            })
    }

    fn turn_off_open_at_login() -> Result<(), OsError> {
        remove_value(RUN)
            .and_then(|()| remove_value(STARTUP_APPROVED))
            .map_err(|error| OsError {
                code: Some(i64::from(error.code().0)),
                text: error.message(),
            })
    }

    fn open_at_login_state() -> OpenAtLogin {
        if CURRENT_USER
            .open(RUN)
            .and_then(|key| key.get_type(APP_NAME))
            .is_err()
        {
            return OpenAtLogin::Off;
        }
        match CURRENT_USER
            .open(STARTUP_APPROVED)
            .and_then(|key| key.get_value(APP_NAME))
        {
            Ok(approval)
                if approval.ty() == Type::Bytes
                    && !matches!(approval.first(), Some(0x00 | 0x02)) =>
            {
                OpenAtLogin::Off
            }
            _ => OpenAtLogin::On {
                requires_approval: false,
            },
        }
    }
}

/// Removes the app's value from the current user's key at `path`. A key or value that is not
/// there counts as removed.
fn remove_value(path: &str) -> windows_registry::Result<()> {
    match CURRENT_USER
        .options()
        .read()
        .write()
        .open(path)
        .and_then(|key| key.remove_value(APP_NAME))
    {
        Err(error) if error.code().0.cast_unsigned() != NOT_FOUND => Err(error),
        _ => Ok(()),
    }
}
