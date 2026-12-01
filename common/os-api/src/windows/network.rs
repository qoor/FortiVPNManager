use std::ffi::c_void;
use std::io;
use std::net::Ipv4Addr;
use std::{ptr, slice};

use widestring::{U16CStr, U16CString};
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_NOT_FOUND, ERROR_OBJECT_ALREADY_EXISTS,
    HANDLE, NO_ERROR, WIN32_ERROR,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, ConvertInterfaceAliasToLuid, ConvertInterfaceGuidToLuid,
    ConvertInterfaceLuidToGuid, CreateIpForwardEntry2, CreateUnicastIpAddressEntry,
    DNS_INTERFACE_SETTINGS, DNS_INTERFACE_SETTINGS_VERSION1, DNS_SETTING_NAMESERVER,
    DeleteIpForwardEntry2, FreeMibTable, GetIfEntry2, GetIpForwardTable2, GetIpInterfaceEntry,
    GetUnicastIpAddressTable, InitializeIpForwardEntry, InitializeIpInterfaceEntry,
    InitializeUnicastIpAddressEntry, MIB_IF_ROW2, MIB_IPFORWARD_ROW2, MIB_IPFORWARD_TABLE2,
    MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW,
    MIB_UNICASTIPADDRESS_TABLE, NotifyIpInterfaceChange, NotifyRouteChange2,
    NotifyUnicastIpAddressChange, SetInterfaceDnsSettings, SetIpInterfaceEntry,
};
use windows_sys::Win32::NetworkManagement::Ndis::{IfOperStatusUp, NET_LUID_LH};
use windows_sys::Win32::Networking::WinSock::{
    AF_INET, IN_ADDR, IN_ADDR_0, IpDadStatePreferred, SOCKADDR_IN, SOCKADDR_INET,
};
use windows_sys::core::GUID;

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

/// A route of the system's routing table. Windows forgets the routes added here at a restart.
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

/// The network the device is on; none when it is on no IPv4 network with a router. Of the default
/// routes through a router on a device that is up and has a usable address, the one with the
/// lowest metric is the network's.
///
/// # Errors
///
/// Returns the error when the routes or the addresses cannot be read.
pub fn primary_network() -> io::Result<Option<PrimaryNetwork>> {
    let addresses = addresses()?;
    let mut lowest: Option<(u32, PrimaryNetwork)> = None;
    for route in routes()? {
        let router = ipv4(&route.NextHop);
        if route.DestinationPrefix.PrefixLength != 0 || router.is_unspecified() {
            continue;
        }
        let Ok(device) = interface(route.InterfaceLuid) else {
            continue;
        };
        let alias = U16CStr::from_slice_truncate(&device.Alias)
            .map_or_else(|_| String::new(), U16CStr::to_string_lossy);
        if device.OperStatus != IfOperStatusUp {
            continue;
        }
        let Some(address) = addresses.iter().find(|address| {
            luid_value(address.InterfaceLuid) == luid_value(route.InterfaceLuid)
                && address.DadState == IpDadStatePreferred
        }) else {
            continue;
        };
        let Ok(settings) = ip_interface(route.InterfaceLuid) else {
            continue;
        };
        let metric = route.Metric.saturating_add(settings.Metric);
        if lowest.as_ref().is_none_or(|(lowest, _)| metric < *lowest) {
            let network = PrimaryNetwork {
                device: alias.clone(),
                name: alias,
                address: ipv4(&address.Address),
                prefix_length: address.OnLinkPrefixLength,
                router,
            };
            lowest = Some((metric, network));
        }
    }
    Ok(lowest.map(|(_, network)| network))
}

/// Gives the tunnel device `device` its address alone and its MTU.
///
/// # Errors
///
/// Returns the error when the device does not take a setting.
pub fn set_tunnel_address(device: &str, address: Ipv4Addr, mtu: u32) -> io::Result<()> {
    let luid = luid(device)?;
    let mut row = MIB_UNICASTIPADDRESS_ROW::default();
    // SAFETY: `row` is live for the call, which writes it, BOOLEAN members as 0 or 1.
    unsafe { InitializeUnicastIpAddressEntry(&raw mut row) };
    row.InterfaceLuid = luid;
    row.Address = sockaddr(address);
    row.OnLinkPrefixLength = 32;
    row.DadState = IpDadStatePreferred;
    // SAFETY: `row` is live for the call, which only reads it.
    check(unsafe { CreateUnicastIpAddressEntry(&raw const row) })?;
    let mut settings = ip_interface(luid)?;
    settings.NlMtu = mtu;
    settings.SitePrefixLength = 0;
    // SAFETY: `settings` is live for the call, which reads it and writes the LUID back.
    check(unsafe { SetIpInterfaceEntry(&raw mut settings) })
}

/// Adds `route`.
///
/// # Errors
///
/// Returns the error when the system does not take the route, as when its device is gone.
pub fn add_route(route: &Route) -> io::Result<Added> {
    let row = forward_row(route)?;
    // SAFETY: `row` is live for the call, which only reads it.
    match unsafe { CreateIpForwardEntry2(&raw const row) } {
        NO_ERROR => Ok(Added::New),
        ERROR_OBJECT_ALREADY_EXISTS => Ok(Added::AlreadyThere),
        code => Err(error(code)),
    }
}

/// Deletes `route`. A route that is not there, or whose device is gone, counts as deleted.
///
/// # Errors
///
/// Returns the error when the system does not delete the route.
pub fn delete_route(route: &Route) -> io::Result<()> {
    let Ok(row) = forward_row(route) else {
        return Ok(());
    };
    // SAFETY: `row` is live for the call, which only reads it.
    match unsafe { DeleteIpForwardEntry2(&raw const row) } {
        NO_ERROR | ERROR_NOT_FOUND | ERROR_FILE_NOT_FOUND => Ok(()),
        code => Err(error(code)),
    }
}

/// Makes the route to the destination of `from` go where `to` goes: the new route is added before
/// the old one is deleted, so that the destination is never without one.
///
/// # Errors
///
/// Returns the error when the system does not take the new route or delete the old one.
pub fn move_route(from: &Route, to: &Route) -> io::Result<()> {
    add_route(to)?;
    delete_route(from)
}

/// Where the DNS settings of the tunnel device `device` are written: the device's GUID.
///
/// # Errors
///
/// Returns the error when there is no such device.
pub fn dns_target(device: &str) -> io::Result<String> {
    let luid = luid(device)?;
    let mut guid = GUID::default();
    // SAFETY: Both values are live for the call, which reads the first and writes the second.
    check(unsafe { ConvertInterfaceLuidToGuid(&raw const luid, &raw mut guid) })?;
    Ok(guid_text(guid))
}

/// Makes the servers of `dns` the DNS servers of the device `target` names, in place of its
/// others. Windows keeps them until they are replaced or cleared.
///
/// # Errors
///
/// Returns the error when `target` names no device, or the device does not take them.
pub fn set_dns(target: &str, dns: &Dns) -> io::Result<()> {
    let servers: Vec<String> = dns.servers.iter().map(ToString::to_string).collect();
    write_dns_servers(guid_from_text(target)?, &servers.join(","))
}

/// Clears the DNS servers of the device `target` names. Those of a device that is gone count as
/// cleared.
///
/// # Errors
///
/// Returns the error when `target` names no device, or the device does not clear them.
pub fn clear_dns(target: &str) -> io::Result<()> {
    let guid = guid_from_text(target)?;
    let mut luid = NET_LUID_LH { Value: 0 };
    // SAFETY: Both values are live for the call, which reads the first and writes the second.
    if unsafe { ConvertInterfaceGuidToLuid(&raw const guid, &raw mut luid) } != NO_ERROR {
        return Ok(());
    }
    write_dns_servers(guid, "")
}

/// Watches the network the device is on: `notify` is called each time a route, an address or the
/// state of a device changes. It is called on threads of the system's.
pub struct Watch {
    registrations: Vec<Registration>,
    notify: Context,
}

/// One registration for changes, which the thread that stops the watch cancels.
struct Registration(HANDLE);

// SAFETY: A registration may be cancelled from any thread, and the watch only cancels it.
unsafe impl Send for Registration {}

type Notify = Box<dyn Fn() + Send + Sync>;

/// The `Notify` the registrations call, which the watch frees after it cancels them.
struct Context(*mut Notify);

// SAFETY: The `Notify` may be called and freed on any thread, and the watch only frees it.
unsafe impl Send for Context {}

impl Watch {
    /// Starts watching.
    ///
    /// # Errors
    ///
    /// Returns the error when the changes cannot be watched.
    pub fn start(notify: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        let notify: Notify = Box::new(notify);
        let notify = Context(Box::into_raw(Box::new(notify)));
        let context = notify.0.cast::<c_void>().cast_const();
        let mut watch = Self {
            registrations: Vec::new(),
            notify,
        };
        let mut handle: HANDLE = ptr::null_mut();
        // SAFETY: `context` points to a `Notify` that is freed only after the registration is
        // cancelled, which is all the callback reads; `handle` is live for the call, which writes
        // it.
        let code = unsafe {
            NotifyRouteChange2(
                AF_INET,
                Some(route_changed),
                context,
                false,
                &raw mut handle,
            )
        };
        watch.register(code, handle)?;
        // SAFETY: As above, for the address callback.
        let code = unsafe {
            NotifyUnicastIpAddressChange(
                AF_INET,
                Some(address_changed),
                context,
                false,
                &raw mut handle,
            )
        };
        watch.register(code, handle)?;
        // SAFETY: As above, for the device callback.
        let code = unsafe {
            NotifyIpInterfaceChange(
                AF_INET,
                Some(device_changed),
                context,
                false,
                &raw mut handle,
            )
        };
        watch.register(code, handle)?;
        Ok(watch)
    }

    /// Stops watching. It returns once the calls of `notify` that started have returned, so
    /// `notify` must not wait on what the caller of `stop` holds.
    pub fn stop(self) {
        drop(self);
    }

    /// Keeps the registration `handle` when `code` says it was made.
    fn register(&mut self, code: WIN32_ERROR, handle: HANDLE) -> io::Result<()> {
        check(code)?;
        self.registrations.push(Registration(handle));
        Ok(())
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        for registration in &self.registrations {
            // SAFETY: The handle is a live registration, which is cancelled once.
            unsafe { CancelMibChangeNotify2(registration.0) };
        }
        // SAFETY: The `Notify` came from `Box::into_raw` and is freed once, after every
        // registration that calls it was cancelled, which waits for the calls that started.
        drop(unsafe { Box::from_raw(self.notify.0) });
    }
}

unsafe extern "system" fn route_changed(
    context: *const c_void,
    _: *const MIB_IPFORWARD_ROW2,
    _: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `context` is the `Notify` the watch gave the registration.
    unsafe { notify(context) };
}

unsafe extern "system" fn address_changed(
    context: *const c_void,
    _: *const MIB_UNICASTIPADDRESS_ROW,
    _: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `context` is the `Notify` the watch gave the registration.
    unsafe { notify(context) };
}

unsafe extern "system" fn device_changed(
    context: *const c_void,
    _: *const MIB_IPINTERFACE_ROW,
    _: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `context` is the `Notify` the watch gave the registration.
    unsafe { notify(context) };
}

/// Calls the `Notify` `context` points to.
///
/// # Safety
///
/// `context` points to a `Notify` that lives until the registration that calls it is cancelled.
unsafe fn notify(context: *const c_void) {
    // SAFETY: The caller says `context` points to a live `Notify`.
    let notify = unsafe { &*context.cast::<Notify>() };
    notify();
}

fn check(code: WIN32_ERROR) -> io::Result<()> {
    if code == NO_ERROR {
        Ok(())
    } else {
        Err(error(code))
    }
}

fn error(code: WIN32_ERROR) -> io::Error {
    io::Error::from_raw_os_error(code.cast_signed())
}

/// The LUID of the device named `alias`.
fn luid(alias: &str) -> io::Result<NET_LUID_LH> {
    let alias = U16CString::from_str(alias).map_err(|_| error(ERROR_INVALID_PARAMETER))?;
    let mut luid = NET_LUID_LH { Value: 0 };
    // SAFETY: `alias` is NUL-terminated and `luid` is live for the call, which reads the first and
    // writes the second.
    check(unsafe { ConvertInterfaceAliasToLuid(alias.as_ptr(), &raw mut luid) })?;
    Ok(luid)
}

fn luid_value(luid: NET_LUID_LH) -> u64 {
    // SAFETY: The union's views are plain integers over the same 8 bytes, so any bytes are a
    // valid `Value`.
    unsafe { luid.Value }
}

fn interface(luid: NET_LUID_LH) -> io::Result<MIB_IF_ROW2> {
    let mut row = MIB_IF_ROW2 {
        InterfaceLuid: luid,
        ..Default::default()
    };
    // SAFETY: `row` is live for the call, which reads its LUID and writes the rest. Every member
    // is a plain integer, an array of them or a GUID, so any bytes the system writes are valid.
    check(unsafe { GetIfEntry2(&raw mut row) })?;
    Ok(row)
}

fn ip_interface(luid: NET_LUID_LH) -> io::Result<MIB_IPINTERFACE_ROW> {
    let mut row = MIB_IPINTERFACE_ROW::default();
    // SAFETY: `row` is live for the call, which writes it, BOOLEAN members as 0 or 1.
    unsafe { InitializeIpInterfaceEntry(&raw mut row) };
    row.Family = AF_INET;
    row.InterfaceLuid = luid;
    // SAFETY: `row` is live for the call, which reads its family and LUID and writes the rest,
    // BOOLEAN members as 0 or 1.
    check(unsafe { GetIpInterfaceEntry(&raw mut row) })?;
    Ok(row)
}

/// The IPv4 routes on every device.
fn routes() -> io::Result<Vec<MIB_IPFORWARD_ROW2>> {
    let mut table: *mut MIB_IPFORWARD_TABLE2 = ptr::null_mut();
    // SAFETY: `table` is live for the call, which points it to a table it allocates.
    check(unsafe { GetIpForwardTable2(AF_INET, &raw mut table) })?;
    // SAFETY: After a success, `table` points to a count and that many rows, with BOOLEAN members
    // of 0 or 1, and stays valid until it is freed once, after the rows were copied.
    let rows = unsafe {
        let rows = slice::from_raw_parts(
            (&raw const (*table).Table).cast::<MIB_IPFORWARD_ROW2>(),
            (*table).NumEntries as usize,
        )
        .to_vec();
        FreeMibTable(table.cast());
        rows
    };
    Ok(rows)
}

/// The IPv4 addresses on every device.
fn addresses() -> io::Result<Vec<MIB_UNICASTIPADDRESS_ROW>> {
    let mut table: *mut MIB_UNICASTIPADDRESS_TABLE = ptr::null_mut();
    // SAFETY: `table` is live for the call, which points it to a table it allocates.
    check(unsafe { GetUnicastIpAddressTable(AF_INET, &raw mut table) })?;
    // SAFETY: After a success, `table` points to a count and that many rows, with BOOLEAN members
    // of 0 or 1, and stays valid until it is freed once, after the rows were copied.
    let rows = unsafe {
        let rows = slice::from_raw_parts(
            (&raw const (*table).Table).cast::<MIB_UNICASTIPADDRESS_ROW>(),
            (*table).NumEntries as usize,
        )
        .to_vec();
        FreeMibTable(table.cast());
        rows
    };
    Ok(rows)
}

fn forward_row(route: &Route) -> io::Result<MIB_IPFORWARD_ROW2> {
    let mut row = MIB_IPFORWARD_ROW2::default();
    // SAFETY: `row` is live for the call, which writes it, BOOLEAN members as 0 or 1.
    unsafe { InitializeIpForwardEntry(&raw mut row) };
    row.InterfaceLuid = luid(&route.device)?;
    row.DestinationPrefix.Prefix = sockaddr(route.destination);
    row.DestinationPrefix.PrefixLength = route.prefix_length;
    row.NextHop = sockaddr(route.router.unwrap_or(Ipv4Addr::UNSPECIFIED));
    row.Metric = 0;
    Ok(row)
}

fn write_dns_servers(guid: GUID, servers: &str) -> io::Result<()> {
    let mut servers = U16CString::from_str(servers).map_err(|_| error(ERROR_INVALID_PARAMETER))?;
    let settings = DNS_INTERFACE_SETTINGS {
        Version: DNS_INTERFACE_SETTINGS_VERSION1,
        Flags: u64::from(DNS_SETTING_NAMESERVER),
        NameServer: servers.as_mut_ptr(),
        ..Default::default()
    };
    // SAFETY: `settings` and the list it points to are live for the call, which only reads them.
    check(unsafe { SetInterfaceDnsSettings(guid, &raw const settings) })
}

/// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`, as Windows writes a GUID.
fn guid_text(guid: GUID) -> String {
    let GUID {
        data1,
        data2,
        data3,
        data4: d,
    } = guid;
    format!(
        "{{{data1:08X}-{data2:04X}-{data3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

fn guid_from_text(text: &str) -> io::Result<GUID> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, format!("not a GUID: {text}"));
    let digits: String = text
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .ok_or_else(invalid)?
        .chars()
        .filter(|&c| c != '-')
        .collect();
    if text.len() != 38 || digits.len() != 32 {
        return Err(invalid());
    }
    u128::from_str_radix(&digits, 16)
        .map(GUID::from_u128)
        .map_err(|_| invalid())
}

/// `address` as the calls take it: no port, and zeros past the address.
fn sockaddr(address: Ipv4Addr) -> SOCKADDR_INET {
    let mut raw = SOCKADDR_INET::default();
    raw.Ipv4 = SOCKADDR_IN {
        sin_family: AF_INET,
        sin_addr: IN_ADDR {
            S_un: IN_ADDR_0 {
                S_addr: u32::from_ne_bytes(address.octets()),
            },
        },
        ..Default::default()
    };
    raw
}

/// The IPv4 address in `raw`, of a row read for IPv4.
fn ipv4(raw: &SOCKADDR_INET) -> Ipv4Addr {
    // SAFETY: The union's views are plain integers, so any bytes are valid for each of them.
    Ipv4Addr::from(unsafe { raw.Ipv4.sin_addr.S_un.S_addr }.to_ne_bytes())
}

#[cfg(test)]
mod tests;
