use std::collections::BTreeMap;
use std::io;
use std::net::Ipv4Addr;

use core_foundation::string::CFString;
use fvm_common_os_api::system_configuration::{StoreValue, dynamic_store_value};
use system_configuration::dynamic_store::{SCDynamicStore, SCDynamicStoreBuilder};
use system_configuration::network_configuration::SCNetworkService;
use system_configuration::preferences::SCPreferences;

use crate::network::configuration::PrimaryNetwork;

/// The name this product's calls to the network settings go by.
pub(super) const CALLER: &str = "com.qoor.FortiVPNManager.Helper";
pub(super) const GLOBAL_IPV4: &str = "State:/Network/Global/IPv4";

/// The network the device is on: the primary network service's; none when it is on no IPv4
/// network with a router.
pub(super) fn primary_network() -> io::Result<Option<PrimaryNetwork>> {
    let store = store()?;
    let Some(service) =
        dictionary(&store, GLOBAL_IPV4).and_then(|global| text(&global, "PrimaryService"))
    else {
        return Ok(None);
    };
    let Some(network) =
        dictionary(&store, &service_key(&service, "IPv4")).and_then(|state| network_of(&state))
    else {
        return Ok(None);
    };
    Ok(Some(PrimaryNetwork {
        name: service_name(&service).unwrap_or_else(|| network.device.clone()),
        ..network
    }))
}

/// The network a service's IPv4 state `state` describes, named after its device; none when it
/// lacks the device, the router, the address or a mask.
fn network_of(state: &Values) -> Option<PrimaryNetwork> {
    let first = |key| strings(state, key).and_then(|values| values.into_iter().next());
    let device = text(state, "InterfaceName")?;
    let router = text(state, "Router")?.parse().ok()?;
    let address = first("Addresses")?.parse().ok()?;
    let prefix_length = prefix_length(first("SubnetMasks")?.parse().ok()?)?;
    Some(PrimaryNetwork {
        name: device.clone(),
        device,
        address,
        prefix_length,
        router,
    })
}

fn store() -> io::Result<SCDynamicStore> {
    SCDynamicStoreBuilder::new(CALLER)
        .build()
        .ok_or_else(|| io::Error::other("the network settings cannot be opened"))
}

/// The name of network service `service` in the network settings.
fn service_name(service: &str) -> Option<String> {
    let preferences = SCPreferences::default(&CFString::new(CALLER));
    SCNetworkService::get_services(&preferences)
        .iter()
        .find(|candidate| candidate.id().is_some_and(|id| id == service))?
        .network_interface()?
        .display_name()
        .map(|name| name.to_string())
}

fn service_key(service: &str, entity: &str) -> String {
    format!("State:/Network/Service/{service}/{entity}")
}

type Values = BTreeMap<String, StoreValue>;

fn dictionary(store: &SCDynamicStore, key: &str) -> Option<Values> {
    let StoreValue::Dictionary(values) = dynamic_store_value(store, key)? else {
        return None;
    };
    Some(values)
}

fn text(dictionary: &Values, key: &str) -> Option<String> {
    let StoreValue::Text(text) = dictionary.get(key)? else {
        return None;
    };
    Some(text.clone())
}

fn strings(dictionary: &Values, key: &str) -> Option<Vec<String>> {
    let StoreValue::List(items) = dictionary.get(key)? else {
        return None;
    };
    Some(
        items
            .iter()
            .filter_map(|item| match item {
                StoreValue::Text(text) => Some(text.clone()),
                _ => None,
            })
            .collect(),
    )
}

/// How many bits are set at the front of `mask`, when no bit is set after them.
fn prefix_length(mask: Ipv4Addr) -> Option<u8> {
    let bits = u32::from(mask);
    let length = bits.leading_ones();
    (bits.checked_shl(length).unwrap_or(0) == 0).then(|| u8::try_from(length).expect("at most 32"))
}

#[cfg(test)]
mod tests;
