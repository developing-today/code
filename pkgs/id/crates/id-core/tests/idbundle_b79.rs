#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::idbundle::{IDBUNDLE_MAGIC, IdBundleError, IdBundleV1};

#[test]
fn pack_round_trip_verify_and_atomic_import() {
    let bundle = IdBundleV1::pack(
        "bundle-79",
        "author-a",
        vec![
            (
                "readme.txt".to_owned(),
                "text/plain".to_owned(),
                b"hello".to_vec(),
            ),
            (
                "data/item.bin".to_owned(),
                "application/octet-stream".to_owned(),
                vec![1, 2, 3],
            ),
        ],
    )
    .unwrap();
    assert_eq!(bundle.magic, IDBUNDLE_MAGIC);
    bundle.verify().unwrap();

    let encoded = bundle.to_bytes().unwrap();
    let decoded = IdBundleV1::from_bytes_verified(&encoded).unwrap();
    assert_eq!(decoded, bundle);

    let mut store = BTreeMap::new();
    let imported = decoded.import_atomic_into(&mut store).unwrap();
    assert_eq!(imported, 2);
    assert_eq!(
        store.get("readme.txt").map(Vec::as_slice),
        Some(b"hello".as_slice())
    );
}

#[test]
fn rejects_unsafe_paths_duplicates_and_tampered_entries() {
    assert!(matches!(
        IdBundleV1::pack(
            "b",
            "a",
            vec![("../escape".to_owned(), "text/plain".to_owned(), vec![])]
        ),
        Err(IdBundleError::UnsafeEntryName(_))
    ));
    assert!(matches!(
        IdBundleV1::pack(
            "b",
            "a",
            vec![
                ("dup.txt".to_owned(), "text/plain".to_owned(), b"1".to_vec()),
                ("dup.txt".to_owned(), "text/plain".to_owned(), b"2".to_vec()),
            ],
        ),
        Err(IdBundleError::DuplicateEntry(_))
    ));

    let mut bundle = IdBundleV1::pack(
        "b",
        "a",
        vec![(
            "ok.txt".to_owned(),
            "text/plain".to_owned(),
            b"clean".to_vec(),
        )],
    )
    .unwrap();
    bundle.entries[0].bytes.push(b'!');
    assert!(matches!(
        bundle.verify(),
        Err(IdBundleError::EntryDigestMismatch { .. })
    ));
}
