//! Integration oracle verifying that `IdBundleV1::import_atomic_into` does
//! not mutate `target` when bundle verification fails.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::idbundle::{IdBundleError, IdBundleV1};

#[test]
fn failed_import_leaves_existing_target_completely_untouched() {
    let mut bundle = IdBundleV1::pack(
        "b-rollback",
        "alice",
        vec![
            (
                String::from("existing"),
                String::from("text/plain"),
                b"overwrite-attempt".to_vec(),
            ),
            (
                String::from("new-entry"),
                String::from("text/plain"),
                b"payload".to_vec(),
            ),
        ],
    )
    .expect("pack");
    bundle.entries[1].bytes[0] ^= 0xff;

    let mut target = BTreeMap::new();
    target.insert(String::from("existing"), b"original".to_vec());

    let err = bundle
        .import_atomic_into(&mut target)
        .expect_err("tampered bundle must fail import");
    assert!(matches!(err, IdBundleError::EntryDigestMismatch { .. }));
    assert_eq!(target.len(), 1);
    assert_eq!(
        target.get("existing").map(Vec::as_slice),
        Some(b"original".as_slice())
    );
}
