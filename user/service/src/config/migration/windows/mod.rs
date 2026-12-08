mod forticlient;

use fvm_user_protocol::ui::OsError;
use windows_registry::LOCAL_MACHINE;

use super::{ExistingClientSettings, Migration};
use crate::config::ConfigManager;

/// The key of the machine under which `FortiClient` keeps each SSL VPN connection as a key.
const TUNNELS: &str = r"SOFTWARE\Fortinet\FortiClient\Sslvpn\Tunnels";

/// The code of a registry call on a key or value that is not there: `ERROR_FILE_NOT_FOUND` as an
/// HRESULT.
const NOT_FOUND: u32 = 0x8007_0002;

impl Migration for ConfigManager {
    fn existing_settings() -> Result<Option<ExistingClientSettings>, OsError> {
        first_tunnel().map_err(|error| OsError {
            code: Some(i64::from(error.code().0)),
            text: error.message(),
        })
    }
}

/// Reads the first SSL VPN connection of `FortiClient`. None when `FortiClient` keeps none.
fn first_tunnel() -> windows_registry::Result<Option<ExistingClientSettings>> {
    let tunnels = match LOCAL_MACHINE.open(TUNNELS) {
        Err(error) if error.code().0.cast_unsigned() == NOT_FOUND => return Ok(None),
        tunnels => tunnels?,
    };
    let Some(name) = tunnels.keys()?.next() else {
        return Ok(None);
    };
    let server = match tunnels.open(&name)?.get_string("Server") {
        Err(error) if error.code().0.cast_unsigned() == NOT_FOUND => String::new(),
        server => server?,
    };
    let (host, port) = match forticlient::parse_server(&server) {
        Some((host, port)) => (Some(host), port),
        None => (None, forticlient::DEFAULT_PORT),
    };
    Ok(Some(ExistingClientSettings {
        source: name,
        host,
        port,
        username: None,
        password: None,
        certificate_pins: Vec::new(),
        ignored_keys: Vec::new(),
    }))
}
