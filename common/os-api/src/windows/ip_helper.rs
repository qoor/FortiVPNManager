use std::ffi::c_void;
use std::io;
use std::net::Ipv4Addr;
use std::{ptr, slice};

use widestring::U16CString;
use windows_sys::Win32::Foundation::{ERROR_INVALID_PARAMETER, HANDLE, NO_ERROR, WIN32_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, ConvertInterfaceAliasToLuid, CreateIpForwardEntry2,
    CreateUnicastIpAddressEntry, DeleteIpForwardEntry2, FreeMibTable, GetIfEntry2,
    GetIpForwardTable2, GetIpInterfaceEntry, GetUnicastIpAddressTable, InitializeIpForwardEntry,
    InitializeIpInterfaceEntry, InitializeUnicastIpAddressEntry, MIB_IF_ROW2, MIB_IPFORWARD_ROW2,
    MIB_IPFORWARD_TABLE2, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW,
    MIB_UNICASTIPADDRESS_TABLE, NotifyIpInterfaceChange, NotifyRouteChange2,
    NotifyUnicastIpAddressChange, SetIpInterfaceEntry,
};
use windows_sys::Win32::NetworkManagement::Ndis::NET_LUID_LH;
use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_INET};

/// The IPv4 routes on every interface.
///
/// # Errors
///
/// Returns the error when the routes cannot be read.
pub fn ipv4_forward_table() -> io::Result<Vec<MIB_IPFORWARD_ROW2>> {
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

/// The IPv4 addresses on every interface.
///
/// # Errors
///
/// Returns the error when the addresses cannot be read.
pub fn ipv4_unicast_address_table() -> io::Result<Vec<MIB_UNICASTIPADDRESS_ROW>> {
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

/// The interface whose LUID is `luid`.
///
/// # Errors
///
/// Returns the error when there is no such interface.
pub fn interface_entry(luid: NET_LUID_LH) -> io::Result<MIB_IF_ROW2> {
    let mut row = MIB_IF_ROW2 {
        InterfaceLuid: luid,
        ..Default::default()
    };
    // SAFETY: `row` is live for the call, which reads its LUID and writes the rest. Every member
    // is a plain integer, an array of them or a GUID, so any bytes the system writes are valid.
    check(unsafe { GetIfEntry2(&raw mut row) })?;
    Ok(row)
}

/// The IPv4 settings of the interface whose LUID is `luid`.
///
/// # Errors
///
/// Returns the error when there is no such interface.
pub fn ipv4_interface_entry(luid: NET_LUID_LH) -> io::Result<MIB_IPINTERFACE_ROW> {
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

/// Gives the interface of `row` the settings in it.
///
/// # Errors
///
/// Returns the error when the interface does not take them.
pub fn set_ip_interface_entry(row: &mut MIB_IPINTERFACE_ROW) -> io::Result<()> {
    // SAFETY: `row` is live for the call, which reads it and writes the LUID back.
    check(unsafe { SetIpInterfaceEntry(row) })
}

/// A row for an address, with the system's defaults.
#[must_use]
pub fn initialize_unicast_ip_address_entry() -> MIB_UNICASTIPADDRESS_ROW {
    let mut row = MIB_UNICASTIPADDRESS_ROW::default();
    // SAFETY: `row` is live for the call, which writes it, BOOLEAN members as 0 or 1.
    unsafe { InitializeUnicastIpAddressEntry(&raw mut row) };
    row
}

/// Adds the address `row`.
///
/// # Errors
///
/// Returns the error when the system does not take the address.
pub fn create_unicast_ip_address_entry(row: &MIB_UNICASTIPADDRESS_ROW) -> io::Result<()> {
    // SAFETY: `row` is live for the call, which only reads it.
    check(unsafe { CreateUnicastIpAddressEntry(row) })
}

/// A row for a route, with the system's defaults.
#[must_use]
pub fn initialize_ip_forward_entry() -> MIB_IPFORWARD_ROW2 {
    let mut row = MIB_IPFORWARD_ROW2::default();
    // SAFETY: `row` is live for the call, which writes it, BOOLEAN members as 0 or 1.
    unsafe { InitializeIpForwardEntry(&raw mut row) };
    row
}

/// Adds the route `row`.
///
/// # Errors
///
/// Returns the error when the system does not take the route.
pub fn create_ip_forward_entry(row: &MIB_IPFORWARD_ROW2) -> io::Result<()> {
    // SAFETY: `row` is live for the call, which only reads it.
    check(unsafe { CreateIpForwardEntry2(row) })
}

/// Deletes the route `row`.
///
/// # Errors
///
/// Returns the error when the system does not delete the route.
pub fn delete_ip_forward_entry(row: &MIB_IPFORWARD_ROW2) -> io::Result<()> {
    // SAFETY: `row` is live for the call, which only reads it.
    check(unsafe { DeleteIpForwardEntry2(row) })
}

/// The LUID of the interface named `alias`.
///
/// # Errors
///
/// Returns the error when there is no such interface.
pub fn interface_luid(alias: &str) -> io::Result<NET_LUID_LH> {
    let alias = U16CString::from_str(alias).map_err(|_| error(ERROR_INVALID_PARAMETER))?;
    let mut luid = NET_LUID_LH { Value: 0 };
    // SAFETY: `alias` is NUL-terminated and `luid` is live for the call, which reads the first and
    // writes the second.
    check(unsafe { ConvertInterfaceAliasToLuid(alias.as_ptr(), &raw mut luid) })?;
    Ok(luid)
}

/// The number `luid` holds.
#[must_use]
pub fn luid_value(luid: NET_LUID_LH) -> u64 {
    // SAFETY: The union's views are plain integers over the same 8 bytes, so any bytes are a
    // valid `Value`.
    unsafe { luid.Value }
}

/// The IPv4 address in `raw`, of a row read for IPv4.
#[must_use]
pub fn ipv4(raw: &SOCKADDR_INET) -> Ipv4Addr {
    // SAFETY: The union's views are plain integers, so any bytes are valid for each of them.
    Ipv4Addr::from(unsafe { raw.Ipv4.sin_addr.S_un.S_addr }.to_ne_bytes())
}

type Notify = Box<dyn Fn() + Send + Sync>;

/// A registration for the system's notices of one kind of IPv4 change: `notify` is called on
/// threads of the system's for each change, until the registration is cancelled.
pub struct ChangeNotification {
    handle: HANDLE,
    notify: *mut Notify,
}

// SAFETY: A registration may be cancelled, and its `Notify` called and freed, on any thread, and
// this value only cancels the registration and frees the `Notify`.
unsafe impl Send for ChangeNotification {}

impl ChangeNotification {
    /// Registers `notify` for the changes of the IPv4 routes.
    ///
    /// # Errors
    ///
    /// Returns the error when the system does not register it.
    pub fn notify_ipv4_route_change(notify: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        Self::register(Box::new(notify), |context, handle| {
            // SAFETY: `context` points to a `Notify` that is freed only after the registration is
            // cancelled, which is all the callback reads; `handle` is live for the call, which
            // writes it.
            unsafe { NotifyRouteChange2(AF_INET, Some(route_changed), context, false, handle) }
        })
    }

    /// Registers `notify` for the changes of the IPv4 addresses.
    ///
    /// # Errors
    ///
    /// Returns the error when the system does not register it.
    pub fn notify_ipv4_unicast_address_change(
        notify: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Self::register(Box::new(notify), |context, handle| {
            // SAFETY: As for the routes, for the address callback.
            unsafe {
                NotifyUnicastIpAddressChange(AF_INET, Some(address_changed), context, false, handle)
            }
        })
    }

    /// Registers `notify` for the changes of the IPv4 state of the interfaces.
    ///
    /// # Errors
    ///
    /// Returns the error when the system does not register it.
    pub fn notify_ipv4_interface_change(
        notify: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Self::register(Box::new(notify), |context, handle| {
            // SAFETY: As for the routes, for the interface callback.
            unsafe {
                NotifyIpInterfaceChange(AF_INET, Some(interface_changed), context, false, handle)
            }
        })
    }

    /// Cancels the registration. It returns once the calls of `notify` that started have
    /// returned, so `notify` must not wait on what the caller holds.
    pub fn cancel(self) {
        drop(self);
    }

    /// Makes the registration `register` asks for, which calls `notify`.
    fn register(
        notify: Notify,
        register: impl FnOnce(*const c_void, *mut HANDLE) -> WIN32_ERROR,
    ) -> io::Result<Self> {
        let notify = Box::into_raw(Box::new(notify));
        let mut handle: HANDLE = ptr::null_mut();
        let code = register(notify.cast::<c_void>().cast_const(), &raw mut handle);
        if code != NO_ERROR {
            // SAFETY: The `Notify` came from `Box::into_raw`, and no registration calls it.
            drop(unsafe { Box::from_raw(notify) });
            return Err(error(code));
        }
        Ok(Self { handle, notify })
    }
}

impl Drop for ChangeNotification {
    fn drop(&mut self) {
        // SAFETY: The handle is a live registration, which is cancelled once.
        unsafe { CancelMibChangeNotify2(self.handle) };
        // SAFETY: The `Notify` came from `Box::into_raw` and is freed once, after the registration
        // that calls it was cancelled, which waits for the calls that started.
        drop(unsafe { Box::from_raw(self.notify) });
    }
}

unsafe extern "system" fn route_changed(
    context: *const c_void,
    _: *const MIB_IPFORWARD_ROW2,
    _: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `context` is the `Notify` the registration was given.
    unsafe { notify(context) };
}

unsafe extern "system" fn address_changed(
    context: *const c_void,
    _: *const MIB_UNICASTIPADDRESS_ROW,
    _: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `context` is the `Notify` the registration was given.
    unsafe { notify(context) };
}

unsafe extern "system" fn interface_changed(
    context: *const c_void,
    _: *const MIB_IPINTERFACE_ROW,
    _: MIB_NOTIFICATION_TYPE,
) {
    // SAFETY: `context` is the `Notify` the registration was given.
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

#[cfg(test)]
mod tests;
