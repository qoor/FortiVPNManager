use std::ffi::c_void;
use std::io;
use std::net::Ipv4Addr;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::runloop::{
    CFRunLoop, CFRunLoopSource, CFRunLoopSourceInvalidate, kCFRunLoopDefaultMode,
};
use core_foundation::string::CFString;
use system_configuration::dynamic_store::{
    SCDynamicStore, SCDynamicStoreBuilder, SCDynamicStoreCallBackContext,
};
use system_configuration::network_configuration::SCNetworkService;
use system_configuration::preferences::SCPreferences;

const IFCONFIG: &str = "/sbin/ifconfig";
const ROUTE: &str = "/sbin/route";
/// The name this product's calls to the network settings go by.
const CALLER: &str = "com.qoor.FortiVPNManager.Helper";
/// The network service a tunnel's DNS settings are written under.
const DNS_SERVICE: &str = "com.qoor.FortiVPNManager.Helper.VPN";
const GLOBAL_IPV4: &str = "State:/Network/Global/IPv4";
const SERVICES_IPV4: &str = "State:/Network/Service/[^/]+/IPv4";

/// The network the device sends what no tunnel takes by.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PrimaryNetwork {
    /// The name the OS gives the device that reaches the network.
    pub device: String,
    /// The name the user knows the network by.
    pub name: String,
    pub address: Ipv4Addr,
    pub prefix_length: u8,
    pub router: Ipv4Addr,
}

/// A route of the system's routing table.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Route {
    pub destination: Ipv4Addr,
    pub prefix_length: u8,
    /// The device the route goes out by.
    pub device: String,
    /// The router the route goes to; none for a route straight onto `device`.
    pub router: Option<Ipv4Addr>,
}

/// What came of adding a route.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Added {
    /// The route was added.
    New,
    /// The same route was in the table already, put there by someone else.
    AlreadyThere,
}

/// The DNS settings of a tunnel.
pub struct Dns {
    pub servers: Vec<Ipv4Addr>,
    /// The domains a short name is tried in.
    pub search_domains: Vec<String>,
    /// The domains whose names the servers answer.
    pub match_domains: Vec<String>,
}

/// The network the device is on: the primary network service's; none when it is on no IPv4
/// network with a router.
///
/// # Errors
///
/// Returns the error when the network settings cannot be read.
pub fn primary_network() -> io::Result<Option<PrimaryNetwork>> {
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

/// Gives the tunnel device `device` its address alone and its MTU, and brings it up.
///
/// # Errors
///
/// Returns the error when the device does not take a setting.
pub fn set_tunnel_address(device: &str, address: Ipv4Addr, mtu: u32) -> io::Result<()> {
    let shown = address.to_string();
    let mtu = mtu.to_string();
    run(
        IFCONFIG,
        &[
            device,
            "inet",
            &shown,
            &shown,
            "netmask",
            "255.255.255.255",
            "mtu",
            &mtu,
            "up",
        ],
    )?;
    Ok(())
}

/// Adds `route`. A copy the system made of another route to the same host is replaced.
///
/// # Errors
///
/// Returns the error when the system does not take the route, as when a route to the same
/// destination goes elsewhere.
pub fn add_route(route: &Route) -> io::Result<Added> {
    let Err(error) = change_route("add", route) else {
        return Ok(Added::New);
    };
    if !error.to_string().contains("File exists") {
        return Err(error);
    }
    let found = look_up(route)?;
    if found.flags.contains("WASCLONED") {
        let copy = Route {
            router: found.gateway.parse().ok(),
            ..route.clone()
        };
        change_route("delete", &copy)?;
        change_route("add", route)?;
        return Ok(Added::New);
    }
    match route.router {
        Some(router) if found.gateway == router.to_string() => Ok(Added::AlreadyThere),
        _ => Err(error),
    }
}

/// Deletes `route`. A route that is not there counts as deleted.
///
/// # Errors
///
/// Returns the error when the system does not delete the route.
pub fn delete_route(route: &Route) -> io::Result<()> {
    match change_route("delete", route) {
        Err(error) if error.to_string().contains("not in table") => Ok(()),
        deleted => deleted,
    }
}

/// Makes the route to the destination of `from` go where `to` goes, in one change.
///
/// # Errors
///
/// Returns the error when the system does not change the route.
pub fn move_route(_from: &Route, to: &Route) -> io::Result<()> {
    change_route("change", to)
}

/// Where the DNS settings of the tunnel device `device` are written: the network service of this
/// product's tunnels.
///
/// # Errors
///
/// Returns no error on macOS.
pub fn dns_target(_device: &str) -> io::Result<String> {
    Ok(DNS_SERVICE.to_owned())
}

/// Writes `dns` under `target`, in place of what is there.
///
/// # Errors
///
/// Returns the error when the network settings do not take them.
pub fn set_dns(target: &str, dns: &Dns) -> io::Result<()> {
    let store = store()?;
    if !store.set(service_key(target, "DNS").as_str(), dns_entity(dns)) {
        return Err(io::Error::other("the DNS settings cannot be written"));
    }
    Ok(())
}

/// `dns` as the DNS entity of a network service.
fn dns_entity(dns: &Dns) -> Values {
    let strings = |values: &[String]| {
        let values: Vec<CFString> = values.iter().map(|value| CFString::new(value)).collect();
        CFArray::from_CFTypes(&values).as_CFType()
    };
    let servers: Vec<String> = dns.servers.iter().map(ToString::to_string).collect();
    let mut entries = vec![(CFString::new("ServerAddresses"), strings(&servers))];
    if !dns.search_domains.is_empty() {
        entries.push((CFString::new("SearchDomains"), strings(&dns.search_domains)));
    }
    if !dns.match_domains.is_empty() {
        entries.push((
            CFString::new("SupplementalMatchDomains"),
            strings(&dns.match_domains),
        ));
    }
    CFDictionary::from_CFType_pairs(&entries).to_untyped()
}

/// Removes the DNS settings written under `target`. Settings that are not there count as removed.
///
/// # Errors
///
/// Returns the error when the network settings cannot be reached.
pub fn clear_dns(target: &str) -> io::Result<()> {
    store()?.remove(service_key(target, "DNS").as_str());
    Ok(())
}

/// Watches the network the device is on: `notify` is called each time the IPv4 settings of the
/// system or of one of its network services change. It is called on a thread of its own.
pub struct Watch {
    run_loop: CFRunLoop,
    source: WatchSource,
    thread: JoinHandle<()>,
}

/// The run loop source of a watch, which the thread that stops the watch invalidates.
struct WatchSource(CFRunLoopSource);

// SAFETY: A run loop source may be invalidated from any thread, and the watch only invalidates it.
unsafe impl Send for WatchSource {}

impl Watch {
    /// Starts watching.
    ///
    /// # Errors
    ///
    /// Returns the error when the network settings cannot be watched.
    ///
    /// # Panics
    ///
    /// Panics if the thread that watches cannot be started.
    pub fn start(notify: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        let (started, start) = mpsc::channel();
        let thread = thread::spawn(move || {
            let watching = watch_on_this_thread(Box::new(notify));
            let watching = match watching {
                Ok(source) => {
                    let reply = (CFRunLoop::get_current(), WatchSource(source));
                    started.send(Ok(reply)).is_ok()
                }
                Err(error) => {
                    let _ = started.send(Err(error));
                    false
                }
            };
            if watching {
                CFRunLoop::run_current();
            }
        });
        let (run_loop, source) = start
            .recv()
            .expect("the thread that watches answers before it ends")?;
        Ok(Self {
            run_loop,
            source,
            thread,
        })
    }

    /// Stops watching and waits for the thread that watched to end.
    ///
    /// # Panics
    ///
    /// Panics if `notify` panicked.
    pub fn stop(self) {
        // SAFETY: The source is a live run loop source, which this invalidates once; a run loop
        // without sources returns as soon as it runs, so the thread ends even when it was not
        // running yet.
        unsafe { CFRunLoopSourceInvalidate(self.source.0.as_concrete_TypeRef()) };
        self.run_loop.stop();
        self.thread.join().expect("the thread that watches ends");
    }
}

type Notify = Box<dyn Fn() + Send + Sync>;

/// The run loop source that calls `notify` on this thread's run loop, added to it.
fn watch_on_this_thread(notify: Notify) -> io::Result<CFRunLoopSource> {
    let context = SCDynamicStoreCallBackContext {
        callout: changed,
        info: notify,
    };
    let store = SCDynamicStoreBuilder::new(CALLER)
        .callback_context(context)
        .build()
        .ok_or_else(|| io::Error::other("the network settings cannot be opened"))?;
    let keys = CFArray::from_CFTypes(&[CFString::new(GLOBAL_IPV4)]);
    let patterns = CFArray::from_CFTypes(&[CFString::new(SERVICES_IPV4)]);
    if !store.set_notification_keys(&keys, &patterns) {
        return Err(io::Error::other("the network settings cannot be watched"));
    }
    let source = store
        .create_run_loop_source()
        .ok_or_else(|| io::Error::other("the network settings cannot be watched"))?;
    // SAFETY: The default mode is a constant of Core Foundation.
    CFRunLoop::get_current().add_source(&source, unsafe { kCFRunLoopDefaultMode });
    Ok(source)
}

fn changed(_: SCDynamicStore, _: CFArray<CFString>, notify: &mut Notify) {
    notify();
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

type Values = CFDictionary<*const c_void, *const c_void>;

fn dictionary(store: &SCDynamicStore, key: &str) -> Option<Values> {
    store.get(key)?.downcast_into::<CFDictionary>()
}

fn value(dictionary: &Values, key: &str) -> Option<CFType> {
    let key = CFString::new(key);
    let value = dictionary.find(key.as_concrete_TypeRef().cast())?;
    // SAFETY: The values of a dictionary of the network settings are Core Foundation objects,
    // which this retains for as long as it holds them.
    Some(unsafe { CFType::wrap_under_get_rule(*value) })
}

fn text(dictionary: &Values, key: &str) -> Option<String> {
    Some(value(dictionary, key)?.downcast::<CFString>()?.to_string())
}

fn strings(dictionary: &Values, key: &str) -> Option<Vec<String>> {
    let array = value(dictionary, key)?.downcast::<CFArray>()?;
    Some(
        array
            .iter()
            .filter_map(|item| {
                // SAFETY: The items of an array of the network settings are Core Foundation
                // objects, which this retains for as long as it holds them.
                let item = unsafe { CFType::wrap_under_get_rule(*item) };
                Some(item.downcast::<CFString>()?.to_string())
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

/// Runs `route -n <verb>` for `route`.
fn change_route(verb: &str, route: &Route) -> io::Result<()> {
    let mut arguments = vec!["-n".to_owned(), verb.to_owned()];
    arguments.extend(destination_arguments(route));
    match route.router {
        Some(router) => arguments.push(router.to_string()),
        None => arguments.extend(["-interface".to_owned(), route.device.clone()]),
    }
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    run(ROUTE, &arguments).map(drop)
}

fn destination_arguments(route: &Route) -> Vec<String> {
    if route.prefix_length == 32 {
        vec!["-host".to_owned(), route.destination.to_string()]
    } else {
        vec![
            "-net".to_owned(),
            format!("{}/{}", route.destination, route.prefix_length),
        ]
    }
}

/// The route the table has to the destination of `route`, as `route -n get` shows it.
struct Found {
    gateway: String,
    flags: String,
}

fn look_up(route: &Route) -> io::Result<Found> {
    let mut arguments = vec!["-n".to_owned(), "get".to_owned()];
    arguments.extend(destination_arguments(route));
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    Ok(found(&run(ROUTE, &arguments)?))
}

/// The route `shown`, what `route -n get` wrote, is about.
fn found(shown: &str) -> Found {
    let field = |name: &str| {
        shown
            .lines()
            .find_map(|line| line.trim().strip_prefix(name))
            .map_or_else(String::new, |value| value.trim().to_owned())
    };
    Found {
        gateway: field("gateway:"),
        flags: field("flags:"),
    }
}

/// Runs `program` with `arguments` and returns what it wrote. Anything written to stderr counts as
/// a failure.
fn run(program: &str, arguments: &[&str]) -> io::Result<String> {
    let output = Command::new(program)
        .args(arguments)
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .stdin(Stdio::null())
        .output()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() || !stderr.trim().is_empty() {
        return Err(io::Error::other(format!(
            "{program} {} failed ({}): {}",
            arguments.join(" "),
            output.status,
            stderr.trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests;
