use std::env;
use std::fs;
use std::path::Path;

use fvm_common_os_api::service_management::{
    MainAppStatus, main_app_status, register_main_app, unregister_main_app,
};
use fvm_user_protocol::ui::{OpenAtLogin, OsError};

use super::LoginItem;
use crate::config::ConfigManager;

/// Where the installer puts the app.
const INSTALLED_BUNDLE: &str = "/Applications/FortiVPNManager.app";

impl LoginItem for ConfigManager {
    fn is_installed_copy() -> bool {
        env::current_exe()
            .and_then(fs::canonicalize)
            .is_ok_and(|executable| {
                executable.ancestors().nth(3) == Some(Path::new(INSTALLED_BUNDLE))
            })
    }

    fn turn_on_open_at_login() -> Result<(), OsError> {
        register_main_app().map_err(|error| OsError {
            code: Some(error.code as i64),
            text: error.description,
        })
    }

    fn turn_off_open_at_login() -> Result<(), OsError> {
        unregister_main_app().map_err(|error| OsError {
            code: Some(error.code as i64),
            text: error.description,
        })
    }

    fn open_at_login_state() -> OpenAtLogin {
        match main_app_status() {
            MainAppStatus::Enabled => OpenAtLogin::On {
                requires_approval: false,
            },
            MainAppStatus::RequiresApproval => OpenAtLogin::On {
                requires_approval: true,
            },
            MainAppStatus::NotRegistered | MainAppStatus::NotFound => OpenAtLogin::Off,
        }
    }
}
