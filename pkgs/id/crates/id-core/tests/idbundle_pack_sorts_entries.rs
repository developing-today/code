//! Integration oracle verifying that `IdBundleV1::pack` sorts entries
//! canonically by name, stamps `IDBUNDLE_MAGIC`, and passes verification.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::idbundle::{IDBUNDLE_MAGIC, IdBundleV1};

#[test]
fn pack_sorts_entries_by_name_and_verifies() {
    let bundle = IdBundleV1::pack(
        "bundle-order-1",
        "alice",
        vec![
            (
                String::from("z/last.txt"),
                String::from("text/plain"),
                b"z".to_vec(),
            ),
            (
                String::from("a/first.txt"),
                String::from("text/plain"),
                b"a".to_vec(),
            ),
            (
                String::from("m/mid.bin"),
                String::from("application/octet-stream"),
                vec![1, 2],
            ),
        ],
    )
    .expect("pack valid entries");

    assert_eq!(bundle.magic, IDBUNDLE_MAGIC);
    assert_eq!(bundle.bundle_id, "bundle-order-1");
    assert_eq!(bundle.author, "alice");
    let names: Vec<&str> = bundle.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["a/first.txt", "m/mid.bin", "z/last.txt"]);
    assert_eq!(bundle.manifest_blake3.len(), 64);
    assert!(bundle.verify().is_ok());
}
