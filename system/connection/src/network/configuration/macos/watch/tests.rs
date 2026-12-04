use super::*;

#[test]
fn a_watch_stops_at_once_after_it_starts() {
    stop_watch(start_watch(|| {}).unwrap());
}
