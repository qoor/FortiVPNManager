use super::*;

#[test]
fn the_linked_library_is_openconnect_9_21() {
    assert!(version().starts_with("9.21"), "{}", version());
}
