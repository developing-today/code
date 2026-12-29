#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::idbundle`.
//!
//! Covers `IDBUNDLE_MAGIC`, `IdBundleV1::pack` / `to_bytes` / `from_bytes_verified`
//! / `verify`, unsafe path and duplicate entry rejection, and `IdBundleV2Writer` /
//! `verify_idbundle_v2` / `copy_verified_idbundle_v2_entry`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Cursor;

use id_core::idbundle::{
    IDBUNDLE_MAGIC, IdBundleError, IdBundleV1, IdBundleV2Writer, copy_verified_idbundle_v2_entry,
    verify_idbundle_v2,
};

#[test]
fn idbundle_v1_pack_and_roundtrip_table() {
    assert_eq!(IDBUNDLE_MAGIC, "IDBUNDLE/1");

    let bundle = IdBundleV1::pack(
        "bundle-01",
        "author-a",
        vec![
            (
                "notes/b.txt".to_owned(),
                "text/plain".to_owned(),
                b"bravo".to_vec(),
            ),
            (
                "notes/a.txt".to_owned(),
                "text/plain".to_owned(),
                b"alpha".to_vec(),
            ),
        ],
    )
    .expect("pack valid bundle");

    assert_eq!(bundle.magic, IDBUNDLE_MAGIC);
    // Entries are canonically sorted by name.
    assert_eq!(bundle.entries[0].name, "notes/a.txt");
    assert_eq!(bundle.entries[1].name, "notes/b.txt");
    assert!(bundle.verify().is_ok());

    let encoded = bundle.to_bytes().expect("encode v1");
    let decoded = IdBundleV1::from_bytes_verified(&encoded).expect("decode and verify v1");
    assert_eq!(decoded, bundle);

    // Tampering a payload byte triggers EntryDigestMismatch.
    let mut tampered = bundle.clone();
    tampered.entries[0].bytes[0] ^= 0xff;
    assert!(matches!(
        tampered.verify(),
        Err(IdBundleError::EntryDigestMismatch { .. })
    ));

    // Tampering manifest_blake3 triggers ManifestDigestMismatch.
    let mut bad_manifest = bundle;
    bad_manifest.manifest_blake3 = "0".repeat(64);
    assert!(matches!(
        bad_manifest.verify(),
        Err(IdBundleError::ManifestDigestMismatch { .. })
    ));
}

#[test]
fn idbundle_v1_rejects_unsafe_paths_and_duplicates_table() {
    let unsafe_paths = [
        "",
        "/abs/path.txt",
        "../escape.txt",
        "a/../b.txt",
        "a\\b.txt",
    ];

    for bad in unsafe_paths {
        let res = IdBundleV1::pack(
            "bundle-bad",
            "author-a",
            vec![(bad.to_owned(), "text/plain".to_owned(), b"x".to_vec())],
        );
        assert!(
            matches!(res, Err(IdBundleError::UnsafeEntryName(_))),
            "expected UnsafeEntryName for {bad:?}, got {res:?}"
        );
    }

    let dup = IdBundleV1::pack(
        "bundle-dup",
        "author-a",
        vec![
            (
                "same.txt".to_owned(),
                "text/plain".to_owned(),
                b"1".to_vec(),
            ),
            (
                "same.txt".to_owned(),
                "text/plain".to_owned(),
                b"2".to_vec(),
            ),
        ],
    );
    assert_eq!(
        dup,
        Err(IdBundleError::DuplicateEntry("same.txt".to_owned()))
    );
}

#[test]
fn idbundle_v2_writer_verify_and_extract_roundtrip() {
    let payload_a = b"first entry payload bytes";
    let payload_b = b"second entry payload";

    let mut writer = IdBundleV2Writer::new(Vec::<u8>::new()).expect("init v2 writer");
    writer
        .add_entry(
            "data/first.bin",
            "application/octet-stream",
            payload_a.len() as u64,
            Cursor::new(payload_a),
        )
        .expect("add first");
    writer
        .add_entry(
            "data/second.bin",
            "application/octet-stream",
            payload_b.len() as u64,
            Cursor::new(payload_b),
        )
        .expect("add second");
    let archive = writer.finish().expect("finish v2 archive");

    let mut cursor = Cursor::new(archive.as_slice());
    let verified = verify_idbundle_v2(&mut cursor).expect("verify v2");
    assert_eq!(verified.len(), 2);
    assert_eq!(verified[0].name, "data/first.bin");
    assert_eq!(verified[0].length, payload_a.len() as u64);
    assert_eq!(verified[1].name, "data/second.bin");
    assert_eq!(verified[1].length, payload_b.len() as u64);

    let mut extracted = Vec::new();
    let entry = copy_verified_idbundle_v2_entry(&mut cursor, "data/second.bin", &mut extracted)
        .expect("copy verified entry");
    assert_eq!(entry.name, "data/second.bin");
    assert_eq!(extracted, payload_b);

    let mut missing = Vec::new();
    assert_eq!(
        copy_verified_idbundle_v2_entry(&mut cursor, "data/missing.bin", &mut missing),
        Err(IdBundleError::EntryNotFound("data/missing.bin".to_owned()))
    );
}
