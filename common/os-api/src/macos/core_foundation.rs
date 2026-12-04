use core_foundation::base::TCFType;
use core_foundation::runloop::{
    CFRunLoop, CFRunLoopSource, CFRunLoopSourceInvalidate, kCFRunLoopDefaultMode,
};

use super::system_configuration::DynamicStore;

/// A run loop source added to a run loop, which another thread may invalidate.
pub struct RunLoopSource(CFRunLoopSource);

// SAFETY: A run loop source may be invalidated and released from any thread, and this value only
// invalidates and releases it. It is made only from the source of a `DynamicStore`, which holds
// the store, whose only data is its `notify` function, which is `Send`.
unsafe impl Send for RunLoopSource {}

impl RunLoopSource {
    /// Adds the run loop source of `store` to the run loop of this thread, in the default mode;
    /// none when the source cannot be made.
    #[must_use]
    pub fn add_to_current_run_loop(store: &DynamicStore) -> Option<Self> {
        let source = store.run_loop_source()?;
        // SAFETY: The default mode is a constant of Core Foundation.
        CFRunLoop::get_current().add_source(&source, unsafe { kCFRunLoopDefaultMode });
        Some(Self(source))
    }

    /// Invalidates the source: it leaves the run loops it was added to.
    pub fn invalidate(&self) {
        // SAFETY: The source is a live run loop source; one invalidated before is left as it is.
        unsafe { CFRunLoopSourceInvalidate(self.0.as_concrete_TypeRef()) };
    }
}
