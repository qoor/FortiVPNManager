use super::*;

#[test]
fn the_version_is_the_numbers_of_the_version_file() {
    assert_ne!(VERSION, "");
    assert!(
        VERSION
            .chars()
            .all(|letter| letter.is_ascii_digit() || letter == '.')
    );
}
