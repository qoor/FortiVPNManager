use std::io;
use std::process::{Command, Stdio};

use crate::network::configuration::{Added, Route};

const ROUTE: &str = "/sbin/route";

/// Adds `route`. A copy the system made of another route to the same host is replaced.
pub(super) fn add_route(route: &Route) -> io::Result<Added> {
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
pub(super) fn delete_route(route: &Route) -> io::Result<()> {
    match change_route("delete", route) {
        Err(error) if error.to_string().contains("not in table") => Ok(()),
        deleted => deleted,
    }
}

/// Makes the route to the destination of `from` go where `to` goes, in one change.
pub(super) fn move_route(_from: &Route, to: &Route) -> io::Result<()> {
    change_route("change", to)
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
pub(super) fn run(program: &str, arguments: &[&str]) -> io::Result<String> {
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
