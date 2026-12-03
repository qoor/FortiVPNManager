use super::*;

#[test]
fn the_update_records_are_in_the_programs_folder_of_the_product() {
    let folder = update_folder();
    assert!(folder.ends_with(r"FortiVPNManager\AutoUpdate"));
    assert_eq!(
        folder.parent().and_then(|product| product.parent()),
        env::var_os("ProgramFiles")
            .as_deref()
            .map(std::path::Path::new)
    );
}
