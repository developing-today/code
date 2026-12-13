//! Integration oracle verifying that `IdBundleV1::verify` independently
//! enforces entry path confinement even on manually constructed bundles.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::idbundle::{IdBundleError, IdBundleV1};

#[test]
fn verify_rejects_traversal_entry_path() {
    let mut bundle = IdBundleV1::pack(
        "b-path",
        "alice",
        vec![(
            String::from("safe/file.txt"),
            String::from("text/plain"),
            b"hi".to_vec(),
        )],
    )
    .expect("pack");
    bundle.entries[0].name = String::from("../escape.txt");

    assert_eq!(
        bundle.verify(),
        Err(IdBundleError::UnsafeEntryName(String::from(
            "../escape.txt"
        )))
    );
}
