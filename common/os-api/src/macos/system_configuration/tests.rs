use core_foundation::number::CFNumber;

use super::*;

#[test]
fn a_value_of_the_store_keeps_its_texts_lists_and_dictionaries() {
    let addresses = CFArray::from_CFTypes(&[CFString::new("10.71.161.20")]);
    let state = CFDictionary::from_CFType_pairs(&[
        (
            CFString::new("InterfaceName"),
            CFString::new("en0").as_CFType(),
        ),
        (CFString::new("Addresses"), addresses.as_CFType()),
        (CFString::new("Count"), CFNumber::from(1).as_CFType()),
    ]);
    // SAFETY: The dictionary and the list in it hold Core Foundation objects alone.
    let value = unsafe { store_value(&state.as_CFType()) };
    assert_eq!(
        value,
        Some(StoreValue::Dictionary(BTreeMap::from([
            (
                "Addresses".to_owned(),
                StoreValue::List(vec![StoreValue::Text("10.71.161.20".to_owned())]),
            ),
            (
                "InterfaceName".to_owned(),
                StoreValue::Text("en0".to_owned())
            ),
        ])))
    );
}
