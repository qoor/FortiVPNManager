mod openfortivpn;

use std::path::PathBuf;
use std::{env, fs, io};

use fvm_user_protocol::ui::OsError;

use super::{ExistingClientSettings, Migration};
use crate::config::ConfigManager;

impl Migration for ConfigManager {
    fn existing_settings() -> Result<Option<ExistingClientSettings>, OsError> {
        let home = env::home_dir().expect("the system says where the user's home folder is");
        for path in [
            home.join(".config/openfortivpn/config"),
            PathBuf::from("/opt/homebrew/etc/openfortivpn/openfortivpn/config"),
        ] {
            match fs::read(&path) {
                Ok(bytes) => {
                    return Ok(Some(openfortivpn::parse(
                        path.display().to_string(),
                        &bytes,
                    )));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(OsError {
                        code: error.raw_os_error().map(i64::from),
                        text: error.to_string(),
                    });
                }
            }
        }
        Ok(None)
    }
}
