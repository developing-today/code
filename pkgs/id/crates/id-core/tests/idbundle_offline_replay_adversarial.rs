//! Offline-replay adversarial tests for `id_core::idbundle` (`IDBUNDLE/1`).
//!
//! Exercises path traversal, control-character, and duplicate-entry rejection,
//! duplicate JSON key and unknown-field rejection in `from_bytes_verified`,
//! magic / entry-digest / manifest-digest tamper detection, atomic import
//! rollback invariants in `import_atomic_into`, and deterministic canonical
//! packing across input permutations.

#![allow(clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::idbundle::{IDBUNDLE_MAGIC, IdBundleError, IdBundleV1};

fn sample_entries() -> Vec<(String, String, Vec<u8>)> {
    vec![
        (
            "docs/readme.txt".to_owned(),
            "text/plain".to_owned(),
            b"hello sneakernet".to_vec(),
        ),
        (
            "blobs/state.bin".to_owned(),
            "application/octet-stream".to_owned(),
            vec![0x01, 0x02, 0x03, 0x04],
        ),
    ]
}

#[test]
fn offline_replay_idbundle_v1_pack_rejects_unsafe_paths_duplicates_and_controls() {
    for bad_path in [
        "",
        "/etc/passwd",
        "../escape.txt",
        "dir/../escape.txt",
        "dir/./file.txt",
        "dir\\file.txt",
        "dir//file.txt",
        "bad\nname.txt",
        "bad\0name.txt",
    ] {
        let err = IdBundleV1::pack(
            "bundle-1",
            "author-1",
            vec![(bad_path.to_owned(), "text/plain".to_owned(), b"x".to_vec())],
        )
        .expect_err("unsafe path must be rejected");
        assert!(
            matches!(err, IdBundleError::UnsafeEntryName(_)),
            "{bad_path:?}: {err}"
        );
    }

    // Duplicate entry names fail closed.
    let dup = IdBundleV1::pack(
        "bundle-dup",
        "author-1",
        vec![
            (
                "same.txt".to_owned(),
                "text/plain".to_owned(),
                b"a".to_vec(),
            ),
            (
                "same.txt".to_owned(),
                "text/plain".to_owned(),
                b"b".to_vec(),
            ),
        ],
    )
    .expect_err("duplicate entry must fail");
    assert_eq!(dup, IdBundleError::DuplicateEntry("same.txt".to_owned()));

    // Control characters in bundle_id, author, and media_type fail closed.
    assert!(matches!(
        IdBundleV1::pack("bad\nid", "author-1", sample_entries()),
        Err(IdBundleError::InvalidHeader(_))
    ));
    assert!(matches!(
        IdBundleV1::pack("bundle-1", "bad\tauthor", sample_entries()),
        Err(IdBundleError::InvalidHeader(_))
    ));
    assert!(matches!(
        IdBundleV1::pack(
            "bundle-1",
            "author-1",
            vec![("a.txt".to_owned(), "text/plain\n".to_owned(), b"a".to_vec())]
        ),
        Err(IdBundleError::DecodeError(_))
    ));
}

#[test]
fn offline_replay_idbundle_v1_from_bytes_rejects_duplicate_json_keys_and_unknown_fields() {
    let bundle = IdBundleV1::pack("bundle-json", "author-a", sample_entries()).expect("pack");
    let raw = bundle.to_bytes().expect("to_bytes");
    let decoded = IdBundleV1::from_bytes_verified(&raw).expect("round-trip verified");
    assert_eq!(decoded, bundle);

    let json_str = String::from_utf8(raw).expect("utf8 json");

    // Literal duplicate key injection
    let dup_key = json_str.replacen(
        r#""bundle_id":"bundle-json""#,
        r#""bundle_id":"bundle-json","bundle_id":"bundle-evil""#,
        1,
    );
    assert!(matches!(
        IdBundleV1::from_bytes_verified(dup_key.as_bytes()),
        Err(IdBundleError::DecodeError(_))
    ));

    // Unicode-escaped duplicate key injection (\u0061 == 'a')
    let esc_dup_key = json_str.replacen(
        r#""author":"author-a""#,
        r#""author":"author-a","\u0061uthor":"author-b""#,
        1,
    );
    assert!(matches!(
        IdBundleV1::from_bytes_verified(esc_dup_key.as_bytes()),
        Err(IdBundleError::DecodeError(_))
    ));

    // Unknown top-level field rejected by #[serde(deny_unknown_fields)]
    let extra_top = json_str.replacen(
        r#""author":"author-a""#,
        r#""author":"author-a","rogue":true"#,
        1,
    );
    assert!(matches!(
        IdBundleV1::from_bytes_verified(extra_top.as_bytes()),
        Err(IdBundleError::DecodeError(_))
    ));

    // Unknown field inside an entry rejected by #[serde(deny_unknown_fields)]
    let extra_entry = json_str.replacen(
        r#""media_type":"text/plain""#,
        r#""media_type":"text/plain","extra_entry":1"#,
        1,
    );
    assert!(matches!(
        IdBundleV1::from_bytes_verified(extra_entry.as_bytes()),
        Err(IdBundleError::DecodeError(_))
    ));
}

#[test]
fn offline_replay_idbundle_v1_verify_rejects_magic_entry_and_manifest_tampering() {
    let bundle = IdBundleV1::pack("bundle-tamper", "author-a", sample_entries()).expect("pack");
    assert_eq!(bundle.magic, IDBUNDLE_MAGIC);
    assert!(bundle.verify().is_ok());

    // 1. Wrong magic header
    let mut bad_magic = bundle.clone();
    bad_magic.magic = "IDBUNDLE/2".to_owned();
    assert_eq!(
        bad_magic.verify(),
        Err(IdBundleError::InvalidHeader("IDBUNDLE/2".to_owned()))
    );

    // 2. Single-bit payload flip triggers EntryDigestMismatch
    let mut flipped_payload = bundle.clone();
    flipped_payload.entries[0].bytes[0] ^= 0x01;
    assert!(matches!(
        flipped_payload.verify(),
        Err(IdBundleError::EntryDigestMismatch { .. })
    ));

    // 3. Manifest-covered metadata tamper (bundle_id, author, media_type)
    let mut bad_id = bundle.clone();
    bad_id.bundle_id = "bundle-tampered".to_owned();
    assert!(matches!(
        bad_id.verify(),
        Err(IdBundleError::ManifestDigestMismatch { .. })
    ));

    let mut bad_author = bundle.clone();
    bad_author.author = "author-forged".to_owned();
    assert!(matches!(
        bad_author.verify(),
        Err(IdBundleError::ManifestDigestMismatch { .. })
    ));

    let mut bad_media = bundle.clone();
    bad_media.entries[0].media_type = "text/html".to_owned();
    assert!(matches!(
        bad_media.verify(),
        Err(IdBundleError::ManifestDigestMismatch { .. })
    ));

    // 4. Reordering entries invalidates the manifest digest
    let mut reordered = bundle.clone();
    reordered.entries.swap(0, 1);
    assert!(matches!(
        reordered.verify(),
        Err(IdBundleError::ManifestDigestMismatch { .. })
    ));
}

#[test]
fn offline_replay_idbundle_v1_import_atomic_into_leaves_target_untouched_on_failure() {
    let mut target = BTreeMap::new();
    target.insert("existing/keep.txt".to_owned(), b"original".to_vec());

    // Tamper the second entry so verification fails after the first entry passes.
    let mut bad = IdBundleV1::pack("bundle-atomic", "author-a", sample_entries()).expect("pack");
    bad.entries[1].bytes.push(0xFF);
    let err = bad
        .import_atomic_into(&mut target)
        .expect_err("tampered bundle must fail atomic import");
    assert!(matches!(err, IdBundleError::EntryDigestMismatch { .. }));
    assert_eq!(target.len(), 1);
    assert_eq!(
        target.get("existing/keep.txt").map(Vec::as_slice),
        Some(b"original".as_slice())
    );

    // Valid bundle imports all entries atomically while preserving unrelated keys.
    let good = IdBundleV1::pack("bundle-atomic", "author-a", sample_entries()).expect("pack");
    let imported = good
        .import_atomic_into(&mut target)
        .expect("valid atomic import");
    assert_eq!(imported, 2);
    assert_eq!(target.len(), 3);
    assert_eq!(
        target.get("docs/readme.txt").map(Vec::as_slice),
        Some(b"hello sneakernet".as_slice())
    );
    assert_eq!(
        target.get("blobs/state.bin").map(Vec::as_slice),
        Some(&[0x01, 0x02, 0x03, 0x04][..])
    );
}

#[test]
fn offline_replay_idbundle_v1_pack_sorts_entries_deterministically_across_input_orders() {
    let fwd = sample_entries();
    let mut rev = fwd.clone();
    rev.reverse();

    let b_fwd = IdBundleV1::pack("bundle-order", "author-a", fwd).expect("pack fwd");
    let b_rev = IdBundleV1::pack("bundle-order", "author-a", rev).expect("pack rev");

    assert_eq!(b_fwd, b_rev);
    assert_eq!(b_fwd.manifest_blake3, b_rev.manifest_blake3);
    assert_eq!(
        b_fwd.to_bytes().expect("bytes fwd"),
        b_rev.to_bytes().expect("bytes rev")
    );
    assert_eq!(b_fwd.entries[0].name, "blobs/state.bin");
    assert_eq!(b_fwd.entries[1].name, "docs/readme.txt");
}
