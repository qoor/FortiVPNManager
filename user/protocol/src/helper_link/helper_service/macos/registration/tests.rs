use super::*;

#[test]
fn an_enabled_property_list_runs_the_helper() {
    assert_eq!(outcome(LegacyPlistStatus::Enabled), Ok(()));
}

#[test]
fn a_property_list_that_is_not_there_or_not_in_launchd_is_not_installed() {
    for status in [
        LegacyPlistStatus::NotRegistered,
        LegacyPlistStatus::NotFound,
    ] {
        assert_eq!(outcome(status), Err(HelperServiceFailure::NotInstalled));
    }
}

#[test]
fn a_property_list_the_user_turned_off_is_disabled() {
    assert_eq!(
        outcome(LegacyPlistStatus::RequiresApproval),
        Err(HelperServiceFailure::Disabled)
    );
}
