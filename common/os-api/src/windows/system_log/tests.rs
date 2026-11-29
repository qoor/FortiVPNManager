use super::*;

#[test]
fn the_event_log_takes_a_line_of_every_level() {
    let log = SystemLog::open(u16cstr!("FortiVPNManager Test"));
    for level in [Level::Info, Level::Notice, Level::Error, Level::Fault] {
        log.report(level, "a line of the tests").unwrap();
    }
}
