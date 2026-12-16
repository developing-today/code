//! Integration oracle verifying that `IdBundleV1::verify` catches duplicate
//! entry paths injected after packing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::idbundle::{IdBundleError, IdBundleV1};

#[test]
fn verify_rejects_injected_duplicate_entry() {
    let mut bundle = IdBundleV1::pack(
        "b-dup",
        "alice",
        vec![(
            String::from("notes/one.md"),
            String::from("text/markdown"),
            b"1".to_vec(),
        )],
    )
    .expect("pack");
    let dup = bundle.entries[0].clone();
    bundle.entries.push(dup);

    assert_eq!(
        bundle.verify(),
        Err(IdBundleError::DuplicateEntry(String::from("notes/one.md")))
    );
}
