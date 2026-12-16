//! Integration oracle verifying that `IdBundleV1::pack` refuses duplicate
//! entry paths with `IdBundleError::DuplicateEntry`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::idbundle::{IdBundleError, IdBundleV1};

#[test]
fn pack_rejects_duplicate_entry_paths() {
    let err = IdBundleV1::pack(
        "bundle-dup",
        "alice",
        vec![
            (
                String::from("docs/a.md"),
                String::from("text/markdown"),
                b"one".to_vec(),
            ),
            (
                String::from("docs/a.md"),
                String::from("text/markdown"),
                b"two".to_vec(),
            ),
        ],
    )
    .expect_err("duplicate path must fail");

    assert_eq!(
        err,
        IdBundleError::DuplicateEntry(String::from("docs/a.md"))
    );
}
