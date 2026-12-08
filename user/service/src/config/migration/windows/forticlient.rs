/// The port `FortiClient` uses for a `Server` value without one.
pub(super) const DEFAULT_PORT: u16 = 443;

/// The server address and port of a `Server` value of `FortiClient`: `host:port`, or a host
/// alone on port 443. None for any other form.
pub(super) fn parse_server(value: &str) -> Option<(String, u16)> {
    let value = value.trim();
    let (host, port) = match value.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok().filter(|&port| port > 0)?),
        None => (value, DEFAULT_PORT),
    };
    (!host.is_empty() && !host.contains(['/', ':'])).then(|| (host.to_owned(), port))
}

#[cfg(test)]
mod tests;
