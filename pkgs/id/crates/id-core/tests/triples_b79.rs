#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::triples::ROOT_NAME;

#[test]
fn triples_root_name_matches_expected_identifier() {
    assert_eq!(ROOT_NAME, "triples");
    assert!(ROOT_NAME.chars().all(|c| c.is_ascii_lowercase()));
}
