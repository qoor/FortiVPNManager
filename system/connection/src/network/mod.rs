mod exception;
mod tunnel;

use std::collections::BTreeMap;
use std::io;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

use fvm_common_base::protocol::{
    AppResponse, DeviceNetwork, ExceptionRouteStateChange, ExceptionRulesReadRequest,
    ExceptionRulesReadResponse, ExceptionRulesWriteRequest, ExceptionRulesWriteResponse,
    Ipv4Network, LogLevel, SessionId, TunnelRoute, TunnelSetupStep,
};
use fvm_common_base::validation::check_exception_rules;
use fvm_common_os_api::network::{self, Added, Dns, PrimaryNetwork, Route, Watch};
use fvm_system_log::LogManager;
use fvm_system_protocol::service::{
    ExceptionRoute, ExceptionRouteState, ExceptionRoutesRecord, Requester, ServiceClient,
    ServiceMessage, SessionEnd, TunnelRouteState, TunnelSettingsRecord, TunnelSetup,
    TunnelSetupFailure, TunnelSetupOutcome,
};

use self::exception::Rules;

/// One piece of work for the network manager.
pub enum NetworkWork {
    /// Apply a session's tunnel settings to the system.
    SetUpTunnel(TunnelSetup),
    /// Undo the tunnel settings of a session that ended.
    RevertTunnel(SessionEnd),
    /// Replace the user's exception rules.
    WriteExceptionRules(Requester, ExceptionRulesWriteRequest),
    /// Answer with the user's exception rules.
    ReadExceptionRules(Requester, ExceptionRulesReadRequest),
    /// Remove the exception routes of the user whose app is quitting.
    ClearExceptionRoutes(Requester),
    /// Undo tunnel settings an earlier Helper left.
    RevertLeftoverTunnelSettings(TunnelSettingsRecord),
    /// Remove exception routes an earlier Helper left.
    RemoveLeftoverExceptionRoutes(ExceptionRoutesRecord),
    /// Something the network watcher saw.
    NetworkChanged(NetworkChange),
    Stop,
}

/// A change of the network the device is on. What changed is read when the change is taken.
pub struct NetworkChange;

/// The system's network as the VPN needs it: tunnel settings, exception routes and their state.
pub struct NetworkManager {
    service: ServiceClient,
    queue: Sender<NetworkWork>,
    work: Mutex<Receiver<NetworkWork>>,
    /// Set while a change the watch saw waits in the queue, so that the changes it sees meanwhile
    /// are taken with it.
    change_waiting: Arc<AtomicBool>,
    watch: Mutex<Option<Watch>>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The sessions whose tunnel settings are applied, oldest first. The newest one's tunnel
    /// carries the traffic.
    tunnels: Vec<Tunnel>,
    /// Each user's exception rules.
    rules: BTreeMap<u32, Rules>,
    /// The exception routes this Helper added and has not removed.
    routes: Vec<ExceptionRoute>,
    /// The wanted exception routes the system had already, which are not this Helper's to remove.
    found: Vec<ExceptionRoute>,
    /// The networks to send around the tunnels that are on the device's own network.
    on_own_network: Vec<Ipv4Network>,
    /// The network the device is on, as last read.
    network: Option<PrimaryNetwork>,
    /// The wanted exception routes that could not be added.
    failed: Vec<ExceptionRoute>,
    /// The state of the exception routes as last reported.
    reported: ExceptionRouteStateChange,
}

/// The tunnel settings applied for one session.
struct Tunnel {
    session: SessionId,
    device: String,
    /// The networks the system's routing table sends through this tunnel: none once a newer
    /// session's tunnel took them.
    routes: Vec<Ipv4Network>,
    /// The networks of this tunnel's that an exception route sends around it instead.
    left_out: Vec<Ipv4Network>,
    /// The networks among `routes` taken from the tunnel before, while the settings are applied.
    taken: Vec<Ipv4Network>,
    /// The networks that go around this tunnel.
    around: Vec<Ipv4Network>,
    /// Where the DNS settings of this tunnel are written, and what they are, while they are in
    /// place.
    dns: Option<(String, Dns)>,
    /// The gateway the system's traffic went by when the settings were applied.
    gateway: Option<Gateway>,
    /// The route state as last reported.
    route: TunnelRoute,
}

/// Where the system's traffic goes when no tunnel takes it: the router of the network the device
/// is on, and the device that reaches it.
#[derive(PartialEq, Eq)]
struct Gateway {
    device: String,
    router: Ipv4Addr,
}

impl NetworkManager {
    /// Creates the manager with the client it tells the main service through.
    #[must_use]
    pub fn new(service: ServiceClient) -> Self {
        let (queue, work) = mpsc::channel();
        Self {
            service,
            queue,
            work: Mutex::new(work),
            change_waiting: Arc::new(AtomicBool::new(false)),
            watch: Mutex::new(None),
            state: Mutex::new(State::default()),
        }
    }

    /// Makes what the manager needs before it can run: a watch on the network the device is on,
    /// whose changes come as work, and what that network is now. Without the watch the manager
    /// still runs, and the changes of the network go unseen.
    ///
    /// # Panics
    ///
    /// Panics if the network cannot be watched or read and the logs were not made ready.
    pub fn init(&self) {
        let queue = self.queue.clone();
        let waiting = Arc::clone(&self.change_waiting);
        let watch = Watch::start(move || {
            if !waiting.swap(true, Ordering::SeqCst) {
                let _ = queue.send(NetworkWork::NetworkChanged(NetworkChange));
            }
        });
        match watch {
            Ok(watch) => *self.watch.lock().expect("no thread panicked with it") = Some(watch),
            Err(error) => log(
                None,
                LogLevel::Error,
                &format!("the network the device is on cannot be watched: {error}"),
            ),
        }
        match network::primary_network() {
            Ok(network) => self.state().network = network,
            Err(error) => log(None, LogLevel::Error, &cannot_read(&error)),
        }
    }

    /// Puts one piece of work into the manager's queue.
    ///
    /// # Panics
    ///
    /// Panics if the other end of the queue is gone, which the manager holds.
    pub fn push(&self, work: NetworkWork) {
        self.queue
            .send(work)
            .expect("the manager holds the other end of its queue");
    }

    /// Takes the manager's work one at a time until it is told to stop.
    ///
    /// # Panics
    ///
    /// Panics if the logs were not made ready.
    pub fn run(&self) {
        loop {
            match self.next_work() {
                NetworkWork::SetUpTunnel(setup) => self.set_up_tunnel(&setup),
                NetworkWork::RevertTunnel(end) => self.revert_tunnel(&end),
                NetworkWork::WriteExceptionRules(requester, request) => {
                    self.write_exception_rules(requester, &request);
                }
                NetworkWork::ReadExceptionRules(requester, request) => {
                    self.read_exception_rules(requester, &request);
                }
                NetworkWork::ClearExceptionRoutes(requester) => {
                    self.clear_exception_routes(&requester);
                }
                NetworkWork::RevertLeftoverTunnelSettings(record) => {
                    self.revert_leftover_tunnel_settings(record);
                }
                NetworkWork::RemoveLeftoverExceptionRoutes(record) => {
                    self.remove_leftover_exception_routes(record);
                }
                NetworkWork::NetworkChanged(change) => self.follow_network_change(&change),
                NetworkWork::Stop => break,
            }
        }
        self.stop();
    }

    fn next_work(&self) -> NetworkWork {
        self.work
            .lock()
            .expect("no thread panicked with it")
            .recv()
            .expect("the manager holds the other end of its queue")
    }

    fn set_up_tunnel(&self, setup: &TunnelSetup) {
        let mut state = self.state();
        let failure = self.apply_tunnel(&mut state, setup).err();
        match &failure {
            None => log(
                Some(setup.session),
                LogLevel::Info,
                "the tunnel settings are applied",
            ),
            Some(failure) => log(
                Some(setup.session),
                LogLevel::Error,
                &format!(
                    "the tunnel settings cannot be applied: {}: {}",
                    step_name(failure.step),
                    failure.error
                ),
            ),
        }
        self.service
            .push(ServiceMessage::TunnelSetupDone(TunnelSetupOutcome {
                session: setup.session,
                failure,
            }));
    }

    /// Applies the settings of `setup`. What a step that fails leaves of the steps before it is
    /// undone.
    fn apply_tunnel(
        &self,
        state: &mut State,
        setup: &TunnelSetup,
    ) -> Result<(), TunnelSetupFailure> {
        state.network = network::primary_network().map_err(failure(TunnelSetupStep::Network))?;
        let around = tunnel::around(setup);
        if state.network.is_none() && !around.is_empty() {
            return Err(TunnelSetupFailure {
                step: TunnelSetupStep::Network,
                error: "the device is on no network".to_owned(),
            });
        }
        let dns = match tunnel::dns(setup) {
            Some(dns) => Some((
                network::dns_target(&setup.device).map_err(failure(TunnelSetupStep::Dns))?,
                dns,
            )),
            None => None,
        };
        self.service.push(ServiceMessage::TunnelSettingsApplied(
            TunnelSettingsRecord {
                session: setup.session,
                dns: dns.as_ref().map(|(target, _)| target.clone()),
            },
        ));
        let gateway = state.network.as_ref().map(gateway);
        state.tunnels.push(Tunnel {
            session: setup.session,
            device: setup.device.clone(),
            routes: Vec::new(),
            left_out: Vec::new(),
            taken: Vec::new(),
            around: around.clone(),
            dns: None,
            gateway,
            route: TunnelRoute::Kept,
        });
        let applied = self.apply_steps(state, setup, &around, dns);
        if applied.is_err() {
            self.roll_back(state, setup.session);
        }
        applied
    }

    fn apply_steps(
        &self,
        state: &mut State,
        setup: &TunnelSetup,
        around: &[Ipv4Network],
        dns: Option<(String, Dns)>,
    ) -> Result<(), TunnelSetupFailure> {
        network::set_tunnel_address(&setup.device, setup.address, setup.mtu)
            .map_err(failure(TunnelSetupStep::Device))?;
        state.failed.clear();
        let failed = self.update_routes(state);
        if let Some(failed) = failed.iter().find(|failed| around.contains(failed)) {
            return Err(TunnelSetupFailure {
                step: TunnelSetupStep::ExceptionRoutes,
                error: format!("the route to {failed} cannot be added"),
            });
        }
        take_routes(state, setup).map_err(failure(TunnelSetupStep::TunnelRoutes))?;
        if let Some((target, dns)) = dns {
            if let Err(error) = network::set_dns(&target, &dns) {
                restore_dns(state, &target);
                return Err(failure(TunnelSetupStep::Dns)(error));
            }
            self.take_dns(state, target, dns);
        }
        drop_routes_left_behind(state);
        Ok(())
    }

    /// Gives the newest tunnel the DNS settings written under `target`; a tunnel whose settings
    /// were written there no longer has them.
    fn take_dns(&self, state: &mut State, target: String, dns: Dns) {
        let (newest, others) = state
            .tunnels
            .split_last_mut()
            .expect("the tunnel being set up is held");
        for tunnel in others {
            if tunnel
                .dns
                .as_ref()
                .is_some_and(|(written, _)| *written == target)
            {
                tunnel.dns = None;
                self.service.push(ServiceMessage::TunnelSettingsApplied(
                    TunnelSettingsRecord {
                        session: tunnel.session,
                        dns: None,
                    },
                ));
            }
        }
        newest.dns = Some((target, dns));
    }

    /// Undoes what the tunnel settings of `session` left while they were applied: the routes it
    /// took from the tunnel before go back to it, the routes it added go, and the exception routes
    /// it asked for go.
    fn roll_back(&self, state: &mut State, session: SessionId) {
        let Some(index) = position(state, session) else {
            return;
        };
        let tunnel = state.tunnels.remove(index);
        for destination in tunnel
            .routes
            .iter()
            .filter(|destination| !tunnel.taken.contains(destination))
        {
            if let Err(error) = network::delete_route(&tunnel_route(*destination, &tunnel.device)) {
                log(
                    Some(session),
                    LogLevel::Error,
                    &format!("the route to {destination} cannot be removed: {error}"),
                );
            }
        }
        if let Some(before) = state.tunnels.last_mut() {
            for destination in tunnel.taken {
                let from = tunnel_route(destination, &tunnel.device);
                let to = tunnel_route(destination, &before.device);
                match network::move_route(&from, &to) {
                    Ok(()) => before.routes.push(destination),
                    Err(error) => log(
                        Some(before.session),
                        LogLevel::Error,
                        &format!("the route to {destination} cannot be given back: {error}"),
                    ),
                }
            }
        }
        self.update_routes(state);
        self.service.push(ServiceMessage::TunnelSettingsReverted(
            TunnelSettingsRecord { session, dns: None },
        ));
    }

    fn revert_tunnel(&self, end: &SessionEnd) {
        let mut state = self.state();
        self.revert(&mut state, end.session, end.facts.detached);
    }

    /// Undoes the tunnel settings of `session`. Its routes and its address go with its device; the
    /// routes of a session `left_running`, whose device is still open, are removed.
    fn revert(&self, state: &mut State, session: SessionId, left_running: bool) {
        let Some(index) = position(state, session) else {
            return;
        };
        let tunnel = state.tunnels.remove(index);
        if left_running {
            for destination in &tunnel.routes {
                if let Err(error) =
                    network::delete_route(&tunnel_route(*destination, &tunnel.device))
                {
                    log(
                        Some(session),
                        LogLevel::Error,
                        &format!("the route to {destination} cannot be removed: {error}"),
                    );
                }
            }
        }
        let mut undone = true;
        if let Some((target, _)) = &tunnel.dns
            && let Err(error) = network::clear_dns(target)
        {
            log(
                Some(session),
                LogLevel::Error,
                &format!("the DNS settings of the tunnel cannot be removed: {error}"),
            );
            undone = false;
        }
        self.update_routes(state);
        if undone {
            log(
                Some(session),
                LogLevel::Info,
                "the tunnel settings are undone",
            );
            self.service.push(ServiceMessage::TunnelSettingsReverted(
                TunnelSettingsRecord {
                    session,
                    dns: tunnel.dns.map(|(target, _)| target),
                },
            ));
        }
    }

    fn write_exception_rules(&self, requester: Requester, request: &ExceptionRulesWriteRequest) {
        let refusal = check_exception_rules(&request.networks, &request.targets).err();
        if refusal.is_none() {
            let mut state = self.state();
            if request.networks.is_empty() && request.targets.is_empty() {
                state.rules.remove(&requester.user);
            } else {
                let rules = Rules {
                    networks: request.networks.clone(),
                    targets: request.targets.clone(),
                };
                state.rules.insert(requester.user, rules);
            }
            self.update_routes(&mut state);
        }
        self.reply(
            requester,
            AppResponse::WriteExceptionRules(ExceptionRulesWriteResponse { refusal }),
        );
    }

    fn read_exception_rules(&self, requester: Requester, _request: &ExceptionRulesReadRequest) {
        let state = self.state();
        let (networks, targets) = state
            .rules
            .get(&requester.user)
            .map_or_else(Default::default, |rules| {
                (rules.networks.clone(), rules.targets.clone())
            });
        let response = ExceptionRulesReadResponse {
            networks,
            targets,
            state: route_state(&state),
        };
        drop(state);
        self.reply(requester, AppResponse::ReadExceptionRules(response));
    }

    fn clear_exception_routes(&self, requester: &Requester) {
        let mut state = self.state();
        state.rules.remove(&requester.user);
        self.update_routes(&mut state);
    }

    fn revert_leftover_tunnel_settings(&self, record: TunnelSettingsRecord) {
        if let Some(target) = &record.dns
            && let Err(error) = network::clear_dns(target)
        {
            log(
                Some(record.session),
                LogLevel::Error,
                &format!("the DNS settings an earlier Helper left cannot be removed: {error}"),
            );
            return;
        }
        log(
            Some(record.session),
            LogLevel::Info,
            "the tunnel settings an earlier Helper left are undone",
        );
        self.service
            .push(ServiceMessage::TunnelSettingsReverted(record));
    }

    /// Takes the routes an earlier Helper left as this one's, which no tunnel or rule asks for
    /// yet, so that they go; a route that cannot be removed stays this Helper's to remove later.
    fn remove_leftover_exception_routes(&self, record: ExceptionRoutesRecord) {
        let mut state = self.state();
        if record.routes.is_empty() {
            self.report_routes(state.routes.clone());
            return;
        }
        for route in record.routes {
            if !state.routes.contains(&route) {
                state.routes.push(route);
            }
        }
        self.update_routes(&mut state);
    }

    fn follow_network_change(&self, _change: &NetworkChange) {
        self.change_waiting.store(false, Ordering::SeqCst);
        let mut state = self.state();
        match network::primary_network() {
            Ok(network) => state.network = network,
            Err(error) => {
                log(None, LogLevel::Error, &cannot_read(&error));
                return;
            }
        }
        let now = state.network.as_ref().map(gateway);
        for tunnel in &mut state.tunnels {
            let route = match (&now, &tunnel.gateway) {
                (None, _) => TunnelRoute::Lost,
                (Some(now), Some(then)) if now == then => TunnelRoute::Kept,
                (Some(_), _) => TunnelRoute::Changed,
            };
            if route == tunnel.route {
                continue;
            }
            tunnel.route = route;
            let line = match &now {
                None => "the device is on no network".to_owned(),
                Some(now) if route == TunnelRoute::Kept => format!(
                    "the traffic goes by {} on {} again, where the tunnel was set up",
                    now.router, now.device
                ),
                Some(now) => format!(
                    "the traffic goes by {} on {}, not where the tunnel was set up",
                    now.router, now.device
                ),
            };
            log(Some(tunnel.session), LogLevel::Info, &line);
            self.service
                .push(ServiceMessage::TunnelRouteStateChanged(TunnelRouteState {
                    session: tunnel.session,
                    route,
                }));
        }
        self.update_routes(&mut state);
    }

    /// Stops watching the network and undoes everything the manager put in the system.
    fn stop(&self) {
        if let Some(watch) = self
            .watch
            .lock()
            .expect("no thread panicked with it")
            .take()
        {
            watch.stop();
        }
        let mut state = self.state();
        state.rules.clear();
        while let Some(session) = state.tunnels.last().map(|tunnel| tunnel.session) {
            self.revert(&mut state, session, false);
        }
        self.update_routes(&mut state);
    }

    /// Brings the exception routes in line with what the tunnels and the rules ask for on the
    /// network the device is on, and the tunnels' routes in line with what goes around them.
    /// Reports the exception routes before and after they change, and their state when it
    /// changed. Returns the destinations of the wanted routes that could not be added.
    fn update_routes(&self, state: &mut State) -> Vec<Ipv4Network> {
        let around: Vec<Ipv4Network> = state
            .tunnels
            .iter()
            .flat_map(|tunnel| tunnel.around.iter().copied())
            .collect();
        let wanted = exception::wanted(
            &around,
            !state.tunnels.is_empty(),
            &state.rules,
            state.network.as_ref(),
        );
        state.on_own_network = wanted.on_own_network;
        state.found.retain(|route| wanted.routes.contains(route));
        state.failed.retain(|route| wanted.routes.contains(route));
        let mut changes = exception::changes(&state.routes, &wanted.routes);
        changes
            .add
            .retain(|route| !state.found.contains(route) && !state.failed.contains(route));
        let to_report = !changes.is_empty();
        if to_report {
            let mut recorded = state.routes.clone();
            recorded.extend(changes.add.iter().cloned());
            self.report_routes(recorded);
        }
        for route in &changes.remove {
            match network::delete_route(&exception_route(route)) {
                Ok(()) => state.routes.retain(|held| held != route),
                Err(error) => log(
                    None,
                    LogLevel::Error,
                    &format!(
                        "the exception route to {} cannot be removed: {error}",
                        route.destination
                    ),
                ),
            }
        }
        leave_out_tunnel_routes(state, &changes.add);
        for route in changes.add {
            match network::add_route(&exception_route(&route)) {
                Ok(Added::New) => state.routes.push(route),
                Ok(Added::AlreadyThere) => state.found.push(route),
                Err(error) => {
                    log(
                        None,
                        LogLevel::Error,
                        &format!(
                            "the exception route to {} cannot be added: {error}",
                            route.destination
                        ),
                    );
                    state.failed.push(route);
                }
            }
        }
        bring_back_tunnel_routes(state);
        if to_report {
            self.report_routes(state.routes.clone());
        }
        let now = route_state(state);
        if now != state.reported {
            state.reported = now.clone();
            self.service
                .push(ServiceMessage::ExceptionRouteStateChanged(
                    ExceptionRouteState(now),
                ));
        }
        state.failed.iter().map(|route| route.destination).collect()
    }

    fn report_routes(&self, routes: Vec<ExceptionRoute>) {
        self.service.push(ServiceMessage::ExceptionRoutesChanged(
            ExceptionRoutesRecord {
                routes,
                unreadable: 0,
            },
        ));
    }

    fn reply(&self, requester: Requester, response: AppResponse) {
        self.service
            .push(ServiceMessage::Replied(requester, response));
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("no thread panicked with it")
    }
}

/// Sends the networks of `setup` through the newest tunnel, the one being set up. A network the
/// tunnel before carries is moved to it; a network sent around the tunnels is left out.
fn take_routes(state: &mut State, setup: &TunnelSetup) -> io::Result<()> {
    let newest = state.tunnels.len() - 1;
    for destination in tunnel::routes(setup) {
        if exception::covers(
            state.routes.iter().chain(&state.found),
            &state.on_own_network,
            destination,
        ) {
            state.tunnels[newest].left_out.push(destination);
            continue;
        }
        let to = tunnel_route(destination, &setup.device);
        let before = state.tunnels[..newest]
            .iter()
            .rposition(|tunnel| tunnel.routes.contains(&destination));
        if let Some(before) = before {
            let from = tunnel_route(destination, &state.tunnels[before].device);
            network::move_route(&from, &to)?;
            state.tunnels[before]
                .routes
                .retain(|carried| *carried != destination);
            state.tunnels[newest].routes.push(destination);
            state.tunnels[newest].taken.push(destination);
        } else if network::add_route(&to)? == Added::New {
            state.tunnels[newest].routes.push(destination);
        }
    }
    Ok(())
}

/// Removes the routes the tunnels before the newest one still carry, now that the newest one's
/// settings are applied.
fn drop_routes_left_behind(state: &mut State) {
    let (newest, others) = state
        .tunnels
        .split_last_mut()
        .expect("the tunnel being set up is held");
    newest.taken.clear();
    for tunnel in others {
        tunnel.left_out.clear();
        for destination in tunnel.routes.drain(..) {
            if let Err(error) = network::delete_route(&tunnel_route(destination, &tunnel.device)) {
                log(
                    Some(tunnel.session),
                    LogLevel::Error,
                    &format!("the route to {destination} cannot be removed: {error}"),
                );
            }
        }
    }
}

/// Removes the tunnels' routes to the networks that the exception routes in place or `adding`, or
/// the device's own network, are to send around them.
fn leave_out_tunnel_routes(state: &mut State, adding: &[ExceptionRoute]) {
    for tunnel in &mut state.tunnels {
        let covered: Vec<Ipv4Network> = tunnel
            .routes
            .iter()
            .copied()
            .filter(|destination| {
                exception::covers(
                    state.routes.iter().chain(&state.found).chain(adding),
                    &state.on_own_network,
                    *destination,
                )
            })
            .collect();
        for destination in covered {
            match network::delete_route(&tunnel_route(destination, &tunnel.device)) {
                Ok(()) => {
                    tunnel.routes.retain(|carried| *carried != destination);
                    tunnel.left_out.push(destination);
                }
                Err(error) => log(
                    Some(tunnel.session),
                    LogLevel::Error,
                    &format!("the route to {destination} cannot be removed: {error}"),
                ),
            }
        }
    }
}

/// Puts back the tunnels' routes to the networks nothing sends around them any more.
fn bring_back_tunnel_routes(state: &mut State) {
    for tunnel in &mut state.tunnels {
        let uncovered: Vec<Ipv4Network> = tunnel
            .left_out
            .iter()
            .copied()
            .filter(|destination| {
                !exception::covers(
                    state.routes.iter().chain(&state.found),
                    &state.on_own_network,
                    *destination,
                )
            })
            .collect();
        for destination in uncovered {
            match network::add_route(&tunnel_route(destination, &tunnel.device)) {
                Ok(added) => {
                    tunnel.left_out.retain(|left| *left != destination);
                    if added == Added::New {
                        tunnel.routes.push(destination);
                    }
                }
                Err(error) => log(
                    Some(tunnel.session),
                    LogLevel::Error,
                    &format!("the route to {destination} cannot be put back: {error}"),
                ),
            }
        }
    }
}

/// Puts back the DNS settings under `target` as they were before the newest tunnel's were tried:
/// those of the tunnel that had them, or none.
fn restore_dns(state: &State, target: &str) {
    let before = state
        .tunnels
        .iter()
        .filter_map(|tunnel| tunnel.dns.as_ref())
        .find(|(written, _)| written == target);
    let restored = match before {
        Some((_, dns)) => network::set_dns(target, dns),
        None => network::clear_dns(target),
    };
    if let Err(error) = restored {
        log(
            None,
            LogLevel::Error,
            &format!("the DNS settings cannot be put back: {error}"),
        );
    }
}

fn position(state: &State, session: SessionId) -> Option<usize> {
    state
        .tunnels
        .iter()
        .position(|tunnel| tunnel.session.0 == session.0)
}

fn gateway(network: &PrimaryNetwork) -> Gateway {
    Gateway {
        device: network.device.clone(),
        router: network.router,
    }
}

/// The state of the exception routes: the network the device is on, and the targets of the rules
/// there whose routes could not be added.
fn route_state(state: &State) -> ExceptionRouteStateChange {
    let targets = state.network.as_ref().map_or_else(Vec::new, |network| {
        exception::targets(&state.rules, network.address)
    });
    ExceptionRouteStateChange {
        network: state.network.as_ref().map(|network| DeviceNetwork {
            name: network.name.clone(),
            address: network.address,
            network: exception::own_network(network),
            router: network.router,
        }),
        failed: state
            .failed
            .iter()
            .map(|route| route.destination)
            .filter(|destination| targets.contains(destination))
            .collect(),
    }
}

fn tunnel_route(destination: Ipv4Network, device: &str) -> Route {
    Route {
        destination: destination.address(),
        prefix_length: destination.prefix_length(),
        device: device.to_owned(),
        router: None,
    }
}

fn exception_route(route: &ExceptionRoute) -> Route {
    Route {
        destination: route.destination.address(),
        prefix_length: route.destination.prefix_length(),
        device: route.device.clone(),
        router: Some(route.router),
    }
}

fn failure(step: TunnelSetupStep) -> impl Fn(io::Error) -> TunnelSetupFailure {
    move |error| TunnelSetupFailure {
        step,
        error: error.to_string(),
    }
}

fn step_name(step: TunnelSetupStep) -> &'static str {
    match step {
        TunnelSetupStep::Network => "reading the network",
        TunnelSetupStep::Device => "the tunnel device",
        TunnelSetupStep::ExceptionRoutes => "the exception routes",
        TunnelSetupStep::TunnelRoutes => "the tunnel routes",
        TunnelSetupStep::Dns => "the DNS settings",
    }
}

fn cannot_read(error: &io::Error) -> String {
    format!("the network the device is on cannot be read: {error}")
}

fn log(session: Option<SessionId>, level: LogLevel, text: &str) {
    LogManager::record_helper(session, level, text);
}
