use std::thread;

use signal_hook::consts::SIGTERM;
use signal_hook::iterator::Signals;

/// Calls `stop` each time launchd asks the Helper to stop with SIGTERM.
pub(super) fn connect_stop_notice(stop: impl Fn() + Send + 'static) {
    let mut signals = Signals::new([SIGTERM]).expect("the SIGTERM handler can be installed");
    thread::spawn(move || {
        for _ in signals.forever() {
            stop();
        }
    });
}
