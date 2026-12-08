use std::path::Path;

use fvm_common_base::protocol::Version;
use fvm_user_protocol::service::{AppState, AppStateValue};
use fvm_user_protocol::ui::FileError;
use serde_json::{Map, Value};

use super::file;

const LOGIN_ITEM_REGISTERED: &str = "loginItemRegistered";
const LAST_NOTIFIED_VERSION: &str = "lastNotifiedUpdateVersion";
const INSTALL_TARGET_VERSION: &str = "updateTargetVersion";
const CONNECTED_BEFORE_UPDATE: &str = "connectedBeforeUpdate";

/// What `app_state.json` holds.
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct AppStateFile {
    pub state: AppState,
    /// Whether the app was once registered to open at login.
    pub login_item_registered: bool,
}

/// Reads `app_state.json` at `path`. A file that is not there or cannot be read gives an empty
/// state; a value that is unknown or wrong counts as not there, and the others are kept.
pub(super) fn read(path: &Path) -> AppStateFile {
    match file::read(path) {
        Ok(Some(content)) => parse(&content.bytes),
        Ok(None) | Err(_) => AppStateFile::default(),
    }
}

/// Puts `value` into `file`, keeping the other values.
pub(super) fn apply(file: &mut AppStateFile, value: AppStateValue) {
    match value {
        AppStateValue::LastNotifiedVersion(version) => file.state.last_notified_version = version,
        AppStateValue::InstallTargetVersion(version) => {
            file.state.install_target_version = version;
        }
        AppStateValue::ConnectedBeforeUpdate(connected) => {
            file.state.connected_before_update = connected;
        }
    }
}

/// Writes the whole of `file` to `app_state.json` at `path`, replacing it in one step.
///
/// # Errors
///
/// Returns why the file could not be written.
pub(super) fn write(path: &Path, file: &AppStateFile) -> Result<(), FileError> {
    file::write_atomically(path, &to_bytes(file))
}

/// The values the JSON text `bytes` holds, as `read` takes them.
fn parse(bytes: &[u8]) -> AppStateFile {
    let Ok(values) = serde_json::from_slice::<Map<String, Value>>(bytes) else {
        return AppStateFile::default();
    };
    let flag = |key: &str| values.get(key).and_then(Value::as_bool).unwrap_or_default();
    let version = |key: &str| {
        values
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| Version::parse(text).is_some())
            .map(str::to_owned)
    };
    AppStateFile {
        state: AppState {
            last_notified_version: version(LAST_NOTIFIED_VERSION),
            install_target_version: version(INSTALL_TARGET_VERSION),
            connected_before_update: flag(CONNECTED_BEFORE_UPDATE),
        },
        login_item_registered: flag(LOGIN_ITEM_REGISTERED),
    }
}

/// The JSON text of `file`, ending in a line break.
fn to_bytes(file: &AppStateFile) -> Vec<u8> {
    let mut values = Map::new();
    values.insert(
        LOGIN_ITEM_REGISTERED.to_owned(),
        Value::Bool(file.login_item_registered),
    );
    if let Some(version) = &file.state.last_notified_version {
        values.insert(
            LAST_NOTIFIED_VERSION.to_owned(),
            Value::String(version.clone()),
        );
    }
    if let Some(version) = &file.state.install_target_version {
        values.insert(
            INSTALL_TARGET_VERSION.to_owned(),
            Value::String(version.clone()),
        );
    }
    if file.state.connected_before_update {
        values.insert(CONNECTED_BEFORE_UPDATE.to_owned(), Value::Bool(true));
    }
    format!("{:#}\n", Value::Object(values)).into_bytes()
}

#[cfg(test)]
mod tests;
