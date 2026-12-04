#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::io;
use std::net::Ipv4Addr;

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

/// What the network manager asks of the OS to read the network the device is on, to put the
/// settings of a tunnel in the system and to watch the network.
pub trait Configuration {
    /// A watch on the network the device is on, while it runs.
    type Watch: Send;

    /// The network the device is on; none when it is on no IPv4 network with a router.
    ///
    /// # Errors
    ///
    /// Returns the error when the network settings cannot be read.
    fn primary_network() -> io::Result<Option<PrimaryNetwork>>;

    /// Gives the tunnel device `device` its address alone and its MTU.
    ///
    /// # Errors
    ///
    /// Returns the error when the device does not take a setting.
    fn set_tunnel_address(device: &str, address: Ipv4Addr, mtu: u32) -> io::Result<()>;

    /// Adds `route`.
    ///
    /// # Errors
    ///
    /// Returns the error when the system does not take the route.
    fn add_route(route: &Route) -> io::Result<Added>;

    /// Deletes `route`. A route that is not there counts as deleted.
    ///
    /// # Errors
    ///
    /// Returns the error when the system does not delete the route.
    fn delete_route(route: &Route) -> io::Result<()>;

    /// Makes the route to the destination of `from` go where `to` goes.
    ///
    /// # Errors
    ///
    /// Returns the error when the system does not change the route.
    fn move_route(from: &Route, to: &Route) -> io::Result<()>;

    /// Starts watching the network the device is on: `notify` is called each time it may have
    /// changed, on a thread that is not the caller's.
    ///
    /// # Errors
    ///
    /// Returns the error when the network cannot be watched.
    fn start_watch(notify: impl Fn() + Send + Sync + 'static) -> io::Result<Self::Watch>;

    /// Stops watching. It returns once the calls of `notify` that started have returned, so
    /// `notify` must not wait on what the caller holds.
    fn stop_watch(watch: Self::Watch);
}
