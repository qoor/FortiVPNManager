use super::*;

#[test]
fn the_event_log_takes_a_line_of_every_type() {
    let log = EventSource::register("FortiVPNManager Test").unwrap();
    for kind in [EventType::Information, EventType::Error] {
        log.report(kind, 1, "a line of the tests").unwrap();
    }
}
