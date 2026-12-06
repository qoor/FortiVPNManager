use super::*;

#[test]
fn a_property_list_that_is_not_there_is_not_registered() {
    assert_eq!(
        legacy_plist_status("/Library/LaunchDaemons/com.qoor.FortiVPNManager.test.missing.plist"),
        LegacyPlistStatus::NotRegistered
    );
}
