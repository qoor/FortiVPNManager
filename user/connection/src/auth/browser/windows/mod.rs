use fvm_common_os_api::shell::shell_open;
use fvm_user_protocol::ui::OsError;

use super::Browser;
use crate::auth::AuthManager;

impl Browser for AuthManager {
    fn open_in_browser(url: &str) -> Result<(), OsError> {
        shell_open(url).map_err(|error| OsError {
            code: error.raw_os_error().map(i64::from),
            text: error.to_string(),
        })
    }
}
