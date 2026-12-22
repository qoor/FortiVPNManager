use std::process::Command;

use fvm_user_protocol::ui::OsError;

use super::Browser;
use crate::auth::AuthManager;

impl Browser for AuthManager {
    fn open_in_browser(url: &str) -> Result<(), OsError> {
        let status = Command::new("/usr/bin/open")
            .arg(url)
            .status()
            .map_err(|error| OsError {
                code: error.raw_os_error().map(i64::from),
                text: error.to_string(),
            })?;
        if status.success() {
            return Ok(());
        }
        Err(OsError {
            code: status.code().map(i64::from),
            text: format!("open {status}"),
        })
    }
}
