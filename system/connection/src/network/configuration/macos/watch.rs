use std::io;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use core_foundation::runloop::CFRunLoop;
use fvm_common_os_api::core_foundation::RunLoopSource;
use fvm_common_os_api::system_configuration::DynamicStore;

use super::primary_network::{CALLER, GLOBAL_IPV4};

const SERVICES_IPV4: &str = "State:/Network/Service/[^/]+/IPv4";

/// Watches the network the device is on: `notify` is called each time the IPv4 settings of the
/// system or of one of its network services change. It is called on a thread of its own.
pub struct Watch {
    run_loop: CFRunLoop,
    source: RunLoopSource,
    thread: JoinHandle<()>,
}

/// Starts watching.
///
/// # Panics
///
/// Panics if the thread that watches cannot be started.
pub(super) fn start_watch(notify: impl Fn() + Send + Sync + 'static) -> io::Result<Watch> {
    let (started, start) = mpsc::channel();
    let thread = thread::spawn(move || {
        let watching = watch_on_this_thread(notify);
        let watching = match watching {
            Ok(source) => {
                let reply = (CFRunLoop::get_current(), source);
                started.send(Ok(reply)).is_ok()
            }
            Err(error) => {
                let _ = started.send(Err(error));
                false
            }
        };
        if watching {
            CFRunLoop::run_current();
        }
    });
    let (run_loop, source) = start
        .recv()
        .expect("the thread that watches answers before it ends")?;
    Ok(Watch {
        run_loop,
        source,
        thread,
    })
}

/// Stops watching and waits for the thread that watched to end.
pub(super) fn stop_watch(watch: Watch) {
    watch.source.invalidate();
    watch.run_loop.stop();
    watch.thread.join().expect("the thread that watches ends");
}

/// The run loop source that calls `notify` on this thread's run loop, added to it.
fn watch_on_this_thread(notify: impl Fn() + Send + 'static) -> io::Result<RunLoopSource> {
    let store = DynamicStore::create(CALLER, notify)
        .ok_or_else(|| io::Error::other("the network settings cannot be opened"))?;
    if !store.set_notification_keys(&[GLOBAL_IPV4], &[SERVICES_IPV4]) {
        return Err(io::Error::other("the network settings cannot be watched"));
    }
    RunLoopSource::add_to_current_run_loop(&store)
        .ok_or_else(|| io::Error::other("the network settings cannot be watched"))
}

#[cfg(test)]
mod tests;
