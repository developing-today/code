//! Integration oracle verifying that `IdBundleV1::import_atomic_into`
//! commits all verified entries and preserves unrelated existing keys.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::idbundle::IdBundleV1;

#[test]
fn import_atomic_commits_all_entries_and_preserves_existing() {
    let bundle = IdBundleV1::pack(
        "b-commit",
        "alice",
        vec![
            (
                String::from("k1"),
                String::from("text/plain"),
                b"v1".to_vec(),
            ),
            (
                String::from("k2"),
                String::from("text/plain"),
                b"v2".to_vec(),
            ),
        ],
    )
    .expect("pack");

    let mut target = BTreeMap::new();
    target.insert(String::from("preexisting"), b"keep".to_vec());

    let imported = bundle
        .import_atomic_into(&mut target)
        .expect("atomic import");
    assert_eq!(imported, 2);
    assert_eq!(target.len(), 3);
    assert_eq!(
        target.get("preexisting").map(Vec::as_slice),
        Some(b"keep".as_slice())
    );
    assert_eq!(target.get("k1").map(Vec::as_slice), Some(b"v1".as_slice()));
    assert_eq!(target.get("k2").map(Vec::as_slice), Some(b"v2".as_slice()));
}
