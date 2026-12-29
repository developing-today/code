//! Integration oracle verifying that tampering `bundle_id`, `author`, or
//! `media_type` fails `verify` with `IdBundleError::ManifestDigestMismatch`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::idbundle::{IdBundleError, IdBundleV1};

#[test]
fn tampering_bundle_metadata_or_media_type_fails_manifest_digest() {
    let base = IdBundleV1::pack(
        "b-meta",
        "alice",
        vec![(
            String::from("doc.txt"),
            String::from("text/plain"),
            b"hello".to_vec(),
        )],
    )
    .expect("pack");

    let mut bad_id = base.clone();
    bad_id.bundle_id = String::from("b-meta-forged");
    assert!(matches!(
        bad_id.verify(),
        Err(IdBundleError::ManifestDigestMismatch { .. })
    ));

    let mut bad_author = base.clone();
    bad_author.author = String::from("mallory");
    assert!(matches!(
        bad_author.verify(),
        Err(IdBundleError::ManifestDigestMismatch { .. })
    ));

    let mut bad_media = base;
    bad_media.entries[0].media_type = String::from("text/html");
    assert!(matches!(
        bad_media.verify(),
        Err(IdBundleError::ManifestDigestMismatch { .. })
    ));
}
