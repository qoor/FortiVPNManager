use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidSleepNotification,
    NSWorkspaceScreensDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNotificationName,
    NSString,
};

/// A notification of the system's workspace.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WorkspaceNotification {
    WillSleep,
    DidWake,
    ScreensDidSleep,
    ScreensDidWake,
}

/// An observer in a notification center, which calls its `notify` function for each notification
/// of one name on the main thread, while the program runs its `NSApplication`.
pub struct NotificationObserver {
    center: Retained<NSNotificationCenter>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

// SAFETY: A notification center may be used from any thread, and this value only takes its
// observer out of the center and releases the two. The observer's only data is its `notify`
// function, which is `Send` and `Sync`.
unsafe impl Send for NotificationObserver {}

impl NotificationObserver {
    /// Adds an observer of `notification` to the notification center of the system's workspace.
    #[must_use]
    pub fn add_to_workspace(
        notification: WorkspaceNotification,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        // SAFETY: The names are constants of AppKit.
        let name = unsafe {
            match notification {
                WorkspaceNotification::WillSleep => NSWorkspaceWillSleepNotification,
                WorkspaceNotification::DidWake => NSWorkspaceDidWakeNotification,
                WorkspaceNotification::ScreensDidSleep => NSWorkspaceScreensDidSleepNotification,
                WorkspaceNotification::ScreensDidWake => NSWorkspaceScreensDidWakeNotification,
            }
        };
        Self::add(
            NSWorkspace::sharedWorkspace().notificationCenter(),
            name,
            notify,
        )
    }

    /// Adds an observer of the notifications other programs post under `name` to the distributed
    /// notification center.
    #[must_use]
    pub fn add_to_distributed(name: &str, notify: impl Fn() + Send + Sync + 'static) -> Self {
        Self::add(
            NSDistributedNotificationCenter::defaultCenter().into_super(),
            &NSString::from_str(name),
            notify,
        )
    }

    /// Takes the observer out of its notification center. A call of `notify` that started may
    /// still run.
    pub fn remove(self) {
        // SAFETY: The observer is the one the center gave for it.
        unsafe { self.center.removeObserver(self.observer.as_ref()) };
    }

    fn add(
        center: Retained<NSNotificationCenter>,
        name: &NSNotificationName,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let block = RcBlock::new(move |_: NonNull<NSNotification>| notify());
        // SAFETY: No object and no queue are given, and the block may be called on any thread.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        Self { center, observer }
    }
}
