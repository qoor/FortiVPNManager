mod primary_network;
mod route;
mod tunnel_address;
mod watch;

use std::io;
use std::net::Ipv4Addr;

use super::{Added, Configuration, PrimaryNetwork, Route};
use crate::network::NetworkManager;

impl Configuration for NetworkManager {
    type Watch = watch::Watch;

    fn primary_network() -> io::Result<Option<PrimaryNetwork>> {
        primary_network::primary_network()
    }

    fn set_tunnel_address(device: &str, address: Ipv4Addr, mtu: u32) -> io::Result<()> {
        tunnel_address::set_tunnel_address(device, address, mtu)
    }

    fn add_route(route: &Route) -> io::Result<Added> {
        route::add_route(route)
    }

    fn delete_route(route: &Route) -> io::Result<()> {
        route::delete_route(route)
    }

    fn move_route(from: &Route, to: &Route) -> io::Result<()> {
        route::move_route(from, to)
    }

    fn start_watch(notify: impl Fn() + Send + Sync + 'static) -> io::Result<watch::Watch> {
        watch::start_watch(notify)
    }

    fn stop_watch(watch: watch::Watch) {
        watch::stop_watch(watch);
    }
}
