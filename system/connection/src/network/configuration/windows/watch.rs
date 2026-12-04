use std::io;
use std::sync::Arc;

use fvm_common_os_api::ip_helper::ChangeNotification;

/// Watches the network the device is on: `notify` is called each time a route, an address or the
/// state of a device changes. It is called on threads of the system's.
pub struct Watch {
    registrations: Vec<ChangeNotification>,
}

/// Starts watching.
pub(super) fn start_watch(notify: impl Fn() + Send + Sync + 'static) -> io::Result<Watch> {
    let notify = Arc::new(notify);
    let call = || {
        let notify = Arc::clone(&notify);
        move || notify()
    };
    let route = ChangeNotification::notify_ipv4_route_change(call())?;
    let address = ChangeNotification::notify_ipv4_unicast_address_change(call())?;
    let device = ChangeNotification::notify_ipv4_interface_change(call())?;
    Ok(Watch {
        registrations: vec![route, address, device],
    })
}

/// Stops watching. It returns once the calls of `notify` that started have returned.
pub(super) fn stop_watch(watch: Watch) {
    for registration in watch.registrations {
        registration.cancel();
    }
}

#[cfg(test)]
mod tests;
