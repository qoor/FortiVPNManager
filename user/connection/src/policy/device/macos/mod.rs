use std::io;
use std::sync::Arc;

use fvm_common_os_api::notification_center::{NotificationObserver, WorkspaceNotification};

use super::Device;
use crate::policy::{ConnectionPolicyManager, OsEvent};

const SCREEN_LOCKED: &str = "com.apple.screenIsLocked";
const SCREEN_UNLOCKED: &str = "com.apple.screenIsUnlocked";

/// Watches the use of the device: `notify` is called on the main thread, before the device sleeps
/// for that it is about to.
pub struct Watch {
    observers: Vec<NotificationObserver>,
}

impl Device for ConnectionPolicyManager {
    type Watch = Watch;

    fn start_watch(notify: impl Fn(OsEvent) + Send + Sync + 'static) -> io::Result<Watch> {
        let notify = Arc::new(notify);
        let tell = |event| {
            let notify = Arc::clone(&notify);
            move || notify(event)
        };
        let workspace = [
            (WorkspaceNotification::WillSleep, OsEvent::Slept),
            (WorkspaceNotification::DidWake, OsEvent::Woke),
            (WorkspaceNotification::ScreensDidSleep, OsEvent::DisplaysOff),
            (WorkspaceNotification::ScreensDidWake, OsEvent::DisplaysOn),
        ];
        let distributed = [
            (SCREEN_LOCKED, OsEvent::ScreenLocked),
            (SCREEN_UNLOCKED, OsEvent::ScreenUnlocked),
        ];
        let observers =
            workspace
                .into_iter()
                .map(|(notification, event)| {
                    NotificationObserver::add_to_workspace(notification, tell(event))
                })
                .chain(distributed.into_iter().map(|(name, event)| {
                    NotificationObserver::add_to_distributed(name, tell(event))
                }))
                .collect();
        Ok(Watch { observers })
    }

    fn stop_watch(watch: Watch) {
        for observer in watch.observers {
            observer.remove();
        }
    }
}
