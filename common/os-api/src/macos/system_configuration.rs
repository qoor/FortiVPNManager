use std::collections::BTreeMap;

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::runloop::CFRunLoopSource;
use core_foundation::string::CFString;
use system_configuration::dynamic_store::{
    SCDynamicStore, SCDynamicStoreBuilder, SCDynamicStoreCallBackContext,
};

/// A value of the system's dynamic store, in Rust's types.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum StoreValue {
    Text(String),
    List(Vec<StoreValue>),
    Dictionary(BTreeMap<String, StoreValue>),
}

/// The value `store` holds under `key`; none when it holds none there, holds one of another type,
/// such as a number, or cannot be read. The values of another type in its lists and dictionaries
/// are left out.
///
/// # Panics
///
/// Panics if a text in the value, a key of its dictionaries included, holds a UTF-16 surrogate
/// without its pair.
#[must_use]
pub fn dynamic_store_value(store: &SCDynamicStore, key: &str) -> Option<StoreValue> {
    let value = store.get(key)?;
    // SAFETY: The dynamic store holds property lists, whose items are Core Foundation objects.
    unsafe { store_value(&value.as_CFType()) }
}

/// `object` in Rust's types; none when it is of another type. The items of a list that are of
/// another type, and the entries of a dictionary whose key is not a text or whose value is of
/// another type, are left out.
///
/// # Safety
///
/// `object`, and each list and dictionary in it, holds Core Foundation objects alone: the items
/// of a list, and the keys and values of a dictionary.
unsafe fn store_value(object: &CFType) -> Option<StoreValue> {
    if let Some(text) = object.downcast::<CFString>() {
        return Some(StoreValue::Text(text.to_string()));
    }
    if let Some(list) = object.downcast::<CFArray>() {
        let items = list.iter().filter_map(|item| {
            // SAFETY: The caller says the items of `object` are Core Foundation objects, which
            // this retains for as long as it holds them.
            let item = unsafe { CFType::wrap_under_get_rule(*item) };
            // SAFETY: The caller says the same of the lists and dictionaries in `item`.
            unsafe { store_value(&item) }
        });
        return Some(StoreValue::List(items.collect()));
    }
    if let Some(dictionary) = object.downcast::<CFDictionary>() {
        let (keys, values) = dictionary.get_keys_and_values();
        let entries = keys.into_iter().zip(values).filter_map(|(key, value)| {
            // SAFETY: The caller says the keys and values of `object` are Core Foundation
            // objects, which this retains for as long as it holds them.
            let (key, value) = unsafe {
                (
                    CFType::wrap_under_get_rule(key),
                    CFType::wrap_under_get_rule(value),
                )
            };
            let key = key.downcast::<CFString>()?.to_string();
            // SAFETY: The caller says the same of the lists and dictionaries in `value`.
            let value = unsafe { store_value(&value) }?;
            Some((key, value))
        });
        return Some(StoreValue::Dictionary(entries.collect()));
    }
    None
}

type Notify = Box<dyn Fn() + Send>;

/// A connection to the system's dynamic store, made with a function it calls each time a value it
/// watches changes, on the run loop its source is added to.
pub struct DynamicStore(SCDynamicStore);

impl DynamicStore {
    /// Connects to the dynamic store as `caller`, with `notify` to call each time a value it
    /// watches changes; none when it cannot connect.
    #[must_use]
    pub fn create(caller: &str, notify: impl Fn() + Send + 'static) -> Option<Self> {
        let context = SCDynamicStoreCallBackContext {
            callout: changed,
            info: Box::new(notify) as Notify,
        };
        SCDynamicStoreBuilder::new(caller)
            .callback_context(context)
            .build()
            .map(Self)
    }

    /// Sets the values it watches to those under `keys` and under the keys that match the regular
    /// expressions `patterns`; false when the store does not take them.
    #[must_use]
    pub fn set_notification_keys(&self, keys: &[&str], patterns: &[&str]) -> bool {
        let keys: Vec<CFString> = keys.iter().map(|key| CFString::new(key)).collect();
        let patterns: Vec<CFString> = patterns
            .iter()
            .map(|pattern| CFString::new(pattern))
            .collect();
        self.0.set_notification_keys(
            &CFArray::from_CFTypes(&keys),
            &CFArray::from_CFTypes(&patterns),
        )
    }

    /// The run loop source of the connection; none when it cannot be made.
    pub(crate) fn run_loop_source(&self) -> Option<CFRunLoopSource> {
        self.0.create_run_loop_source()
    }
}

fn changed(_: SCDynamicStore, _: CFArray<CFString>, notify: &mut Notify) {
    notify();
}

#[cfg(test)]
mod tests;
