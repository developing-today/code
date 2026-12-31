//! Property-based audit tests for `id_sync::old_bytes`
//! (IDEA-0175, Refs #22976, #4406, #25105).
//!
//! Producer-authored static audit suite covering:
//! - Legacy JSON `SignedArtifact` verification round-trip (`profile`, BLAKE3 `digest`,
//!   and byte-identical `original`).
//! - `VerifiedRecord::derive` source-binding (`DerivedView::derived_from`) and error
//!   propagation without mutating `original`.
//! - Profile detection failures (`ProfileError::Empty` and `ProfileError::Unrecognized`).
//! - `MAX_RECORD_BYTES` guard precedence (`OldBytesError::TooLarge` before profile check).
//! - Tampered signed JSON rejection (`OldBytesError::Unverified`) and truncated JSON /
//!   non-envelope CBOR map rejection (`OldBytesError::Malformed`).
//! - Non-empty `Display` formatting across all `OldBytesError` variants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{ProfileError, RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

fn sign_legacy_json(key_seed: [u8; 32], seq: u64, title: &str) -> Vec<u8> {
    let key = SigningKey::from_bytes(&key_seed);
    let artifact = SignedArtifact::sign(
        &key,
        seq,
        "",
        "audit.old_bytes.note",
        serde_json::json!({"title": title}),
    )
    .unwrap();
    serde_json::to_vec(&artifact).unwrap()
}

proptest! {
    #[test]
    fn prop_legacy_artifact_roundtrip_preserves_profile_digest_and_original(
        key_seed in any::<[u8; 32]>(),
        seq in 1u64..=10_000,
        title in "[a-zA-Z0-9 _-]{1,48}",
    ) {
        let bytes = sign_legacy_json(key_seed, seq, &title);
        let record = verify_record(&bytes, &ProfileDispatch::default()).unwrap();

        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());
    }

    #[test]
    fn prop_derived_view_tracks_exact_source_and_rejects_foreign_record(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        title_a in "[a-zA-Z0-9]{1,24}",
        title_b in "[a-zA-Z0-9]{1,24}",
    ) {
        prop_assume!(key_a != key_b || title_a != title_b);

        let bytes_a = sign_legacy_json(key_a, 1, &title_a);
        let bytes_b = sign_legacy_json(key_b, 1, &title_b);
        let rec_a = verify_record(&bytes_a, &ProfileDispatch::default()).unwrap();
        let rec_b = verify_record(&bytes_b, &ProfileDispatch::default()).unwrap();

        let view = rec_a
            .derive("audit/old-bytes-len/v1", |profile, raw| -> Result<usize, ()> {
                if profile == RecordProfile::LegacyArtifactJson {
                    Ok(raw.len())
                } else {
                    Err(())
                }
            })
            .unwrap();

        prop_assert!(view.derived_from(&rec_a));
        prop_assert!(!view.derived_from(&rec_b));
        prop_assert_eq!(view.source_digest, *rec_a.digest());
        prop_assert_eq!(view.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(view.derivation, "audit/old-bytes-len/v1");
        prop_assert_eq!(view.view, bytes_a.len());
        prop_assert_eq!(rec_a.original(), bytes_a.as_slice());

        // Derivation failure propagates unchanged.
        let err: Result<_, &'static str> = rec_a.derive("audit/fail/v1", |_, _| -> Result<(), &'static str> { Err("boom") });
        prop_assert_eq!(err, Err("boom"));
    }

    #[test]
    fn prop_unrecognized_leading_byte_returns_profile_error(
        lead in any::<u8>().prop_filter("not json '{' or cbor map 0xa0..=0xbb", |b| {
            *b != b'{' && !(0xa0..=0xbb).contains(b)
        }),
        tail in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(lead);
        buf.extend_from_slice(&tail);

        prop_assert_eq!(
            verify_record(&buf, &ProfileDispatch::default()),
            Err(OldBytesError::Profile(ProfileError::Unrecognized(lead)))
        );
    }

    #[test]
    fn prop_tampered_signed_artifact_rejected_as_unverified(
        key_seed in any::<[u8; 32]>(),
        seq in 1u64..=1000,
        suffix in "[a-z0-9]{1,16}",
    ) {
        let original_title = format!("orig_{suffix}");
        let tampered_title = format!("modx_{suffix}");
        let bytes = sign_legacy_json(key_seed, seq, &original_title);
        let text = String::from_utf8(bytes).unwrap();
        let tampered = text.replacen(&original_title, &tampered_title, 1);

        prop_assert!(matches!(
            verify_record(tampered.as_bytes(), &ProfileDispatch::default()),
            Err(OldBytesError::Unverified(_))
        ));
    }

    #[test]
    fn prop_truncated_json_and_non_envelope_cbor_rejected_as_malformed(
        key_seed in any::<[u8; 32]>(),
        cut_pct in 1usize..=95,
        cbor_head in 0xa0u8..=0xbbu8,
    ) {
        let mut bytes = sign_legacy_json(key_seed, 1, "truncation_target");
        let cut = (bytes.len() * cut_pct / 100).max(1).min(bytes.len() - 1);
        bytes.truncate(cut);
        prop_assert!(matches!(
            verify_record(&bytes, &ProfileDispatch::default()),
            Err(OldBytesError::Malformed(_))
        ));

        // Single-byte CBOR map header is never a valid signed envelope.
        prop_assert!(matches!(
            verify_record(&[cbor_head], &ProfileDispatch::default()),
            Err(OldBytesError::Malformed(_))
        ));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn prop_oversized_input_rejected_before_profile_check(
        lead in any::<u8>(),
        extra in 1usize..=32,
    ) {
        let mut big = vec![0u8; MAX_RECORD_BYTES + extra];
        big[0] = lead;
        prop_assert_eq!(
            verify_record(&big, &ProfileDispatch::default()),
            Err(OldBytesError::TooLarge)
        );
    }
}

#[test]
fn empty_input_and_error_display_messages_are_well_formed() {
    assert_eq!(
        verify_record(&[], &ProfileDispatch::default()),
        Err(OldBytesError::Profile(ProfileError::Empty))
    );

    let variants = [
        OldBytesError::TooLarge,
        OldBytesError::Profile(ProfileError::Empty),
        OldBytesError::Profile(ProfileError::Unrecognized(0x20)),
        OldBytesError::Malformed("bad".to_owned()),
        OldBytesError::NotCanonical,
        OldBytesError::Unverified("sig".to_owned()),
    ];
    for err in &variants {
        assert!(!err.to_string().is_empty());
    }
    assert!(
        OldBytesError::TooLarge
            .to_string()
            .contains(&MAX_RECORD_BYTES.to_string())
    );
}
