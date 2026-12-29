#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::old_bytes` (Run 151).
//!
//! Covers legacy JSON artifact verification, exact original-byte and BLAKE3
//! digest preservation, `DerivedView` provenance binding and immutability,
//! tamper/truncation/unknown-profile rejection, and `MAX_RECORD_BYTES` cap.

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

fn signed_artifact_bytes(key_seed: &[u8; 32], title: &str, count: u64) -> Vec<u8> {
    let key = SigningKey::from_bytes(key_seed);
    let artifact = SignedArtifact::sign(
        &key,
        1,
        "",
        "example.note",
        serde_json::json!({ "title": title, "count": count }),
    )
    .unwrap();
    serde_json::to_vec(&artifact).unwrap()
}

proptest! {
    #[test]
    fn legacy_artifact_verifies_and_preserves_exact_bytes_and_digest(
        key_seed in any::<[u8; 32]>(),
        title in "[a-zA-Z0-9 _-]{1,40}",
        count in any::<u64>(),
    ) {
        let bytes = signed_artifact_bytes(&key_seed, &title, count);
        let record = verify_record(&bytes, &ProfileDispatch::default()).unwrap();

        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());
    }

    #[test]
    fn derived_views_bind_provenance_and_never_mutate_original_bytes(
        key_seed in any::<[u8; 32]>(),
        title_a in "[a-zA-Z0-9]{1,20}",
        title_b in "[a-zA-Z0-9]{1,20}",
    ) {
        let bytes_a = signed_artifact_bytes(&key_seed, &title_a, 1);
        let record_a = verify_record(&bytes_a, &ProfileDispatch::default()).unwrap();

        let view = record_a
            .derive("artifact-len/v1", |profile, orig| -> Result<(RecordProfile, usize), ()> {
                Ok((profile, orig.len()))
            })
            .unwrap();
        prop_assert!(view.derived_from(&record_a));
        prop_assert_eq!(view.derivation, "artifact-len/v1");
        prop_assert_eq!(view.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(&view.source_digest, record_a.digest());
        prop_assert_eq!(view.view, (RecordProfile::LegacyArtifactJson, bytes_a.len()));
        prop_assert_eq!(record_a.original(), bytes_a.as_slice());

        if title_a != title_b {
            let bytes_b = signed_artifact_bytes(&key_seed, &title_b, 2);
            let record_b = verify_record(&bytes_b, &ProfileDispatch::default()).unwrap();
            prop_assert!(!view.derived_from(&record_b));
        }

        let err: Result<_, &'static str> = record_a.derive("failing/v1", |_, _| Err::<(), _>("nope"));
        prop_assert_eq!(err, Err("nope"));
    }

    #[test]
    fn tampered_legacy_artifact_is_refused_as_unverified(
        key_seed in any::<[u8; 32]>(),
        suffix in "[a-z0-9]{1,16}",
    ) {
        let original_title = format!("orig-{suffix}");
        let tampered_title = format!("modf-{suffix}");
        let bytes = signed_artifact_bytes(&key_seed, &original_title, 7);
        let text = String::from_utf8(bytes).unwrap();
        let tampered = text.replacen(&original_title, &tampered_title, 1);
        prop_assert_ne!(&text, &tampered);

        let res = verify_record(tampered.as_bytes(), &ProfileDispatch::default());
        prop_assert!(matches!(res, Err(OldBytesError::Unverified(_))));
    }

    #[test]
    fn truncated_legacy_artifact_is_refused_as_malformed(
        key_seed in any::<[u8; 32]>(),
        title in "[a-z0-9]{1,20}",
        keep_fraction in 1usize..99usize,
    ) {
        let bytes = signed_artifact_bytes(&key_seed, &title, 3);
        let cut = ((bytes.len() * keep_fraction) / 100).clamp(1, bytes.len() - 1);
        let res = verify_record(&bytes[..cut], &ProfileDispatch::default());
        prop_assert!(matches!(res, Err(OldBytesError::Malformed(_))));
    }

    #[test]
    fn unknown_leading_byte_fails_profile_detection_without_panicking(
        lead in any::<u8>().prop_filter("not json object or cbor map", |b| {
            *b != b'{' && !(0xa0..=0xbf).contains(b)
        }),
        rest in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let mut bytes = Vec::with_capacity(1 + rest.len());
        bytes.push(lead);
        bytes.extend_from_slice(&rest);
        let res = verify_record(&bytes, &ProfileDispatch::default());
        prop_assert!(matches!(res, Err(OldBytesError::Profile(_))));
    }
}

#[test]
fn oversize_bytes_rejected_with_too_large_and_error_display_non_empty() {
    let oversize = vec![b'{'; MAX_RECORD_BYTES + 1];
    assert_eq!(
        verify_record(&oversize, &ProfileDispatch::default()),
        Err(OldBytesError::TooLarge)
    );
    assert!(matches!(
        verify_record(&[], &ProfileDispatch::default()),
        Err(OldBytesError::Profile(_))
    ));
    for err in [
        OldBytesError::TooLarge,
        OldBytesError::Malformed("bad".to_owned()),
        OldBytesError::NotCanonical,
        OldBytesError::Unverified("sig".to_owned()),
    ] {
        assert!(!err.to_string().is_empty());
    }
}
