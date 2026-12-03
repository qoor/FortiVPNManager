use super::*;

#[test]
fn the_app_logs_are_under_the_data_of_the_user() {
    let folder = app_logs();
    assert!(folder.is_absolute());
    assert!(folder.ends_with(r"FortiVPNManager\Logs"));
    assert_eq!(
        folder.parent().and_then(|product| product.parent()),
        env::var_os("LOCALAPPDATA")
            .as_deref()
            .map(std::path::Path::new)
    );
}

#[test]
fn the_helper_logs_are_under_the_data_of_programs() {
    let folder = helper_logs();
    assert!(folder.is_absolute());
    assert!(folder.ends_with(r"FortiVPNManager\Logs"));
    assert_eq!(
        folder.parent().and_then(|product| product.parent()),
        env::var_os("ProgramData")
            .as_deref()
            .map(std::path::Path::new)
    );
}
