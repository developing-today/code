//! Property-based tests for `id_sync::old_bytes`.
//!
//! Covers profile-first verification of legacy JSON signed artifacts,
//! BLAKE3 digest and original-byte immutability, `DerivedView` source
//! tracking, tamper rejection, oversized-record rejection, and unknown-profile
//! refusal.
//!
//! Refs #4406, #22976.

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Valid legacy JSON signed artifacts verify under `RecordProfile::LegacyArtifactJson`,
    /// return the exact BLAKE3 digest of the verified bytes, and retain the original bytes.
    #[test]
    fn prop_legacy_artifact_verifies_preserves_original_and_blake3_digest(
        seed in any::<[u8; 32]>(),
        seq in 1u64..=10_000,
        title in "[a-zA-Z0-9_-]{1,32}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(artifact) = SignedArtifact::sign(
            &key,
            seq,
            "",
            "example.note",
            serde_json::json!({"title": title}),
        ) else {
            prop_assert!(false, "SignedArtifact::sign failed unexpectedly");
            return Ok(());
        };
        let Ok(bytes) = serde_json::to_vec(&artifact) else {
            prop_assert!(false, "serde_json::to_vec failed unexpectedly");
            return Ok(());
        };

        let dispatch = ProfileDispatch::default();
        let Ok(record) = verify_record(&bytes, &dispatch) else {
            prop_assert!(false, "verify_record rejected valid SignedArtifact");
            return Ok(());
        };

        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());
    }

    /// `VerifiedRecord::derive` tags the view with its source digest and profile,
    /// leaves `original()` unchanged, and returns `false` for `derived_from` on
    /// a different verified record.
    #[test]
    fn prop_derived_view_tracks_source_and_never_mutates_original(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        title_a in "[a-z0-9]{1,16}",
        title_b in "[a-z0-9]{1,16}",
    ) {
        prop_assume!(seed_a != seed_b || title_a != title_b);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let Ok(art_a) = SignedArtifact::sign(
            &key_a,
            1,
            "",
            "example.note",
            serde_json::json!({"title": title_a}),
        ) else {
            prop_assert!(false, "art_a sign failed");
            return Ok(());
        };
        let Ok(art_b) = SignedArtifact::sign(
            &key_b,
            2,
            "",
            "example.note",
            serde_json::json!({"title": title_b}),
        ) else {
            prop_assert!(false, "art_b sign failed");
            return Ok(());
        };
        let Ok(bytes_a) = serde_json::to_vec(&art_a) else {
            prop_assert!(false, "bytes_a serialize failed");
            return Ok(());
        };
        let Ok(bytes_b) = serde_json::to_vec(&art_b) else {
            prop_assert!(false, "bytes_b serialize failed");
            return Ok(());
        };

        let dispatch = ProfileDispatch::default();
        let Ok(rec_a) = verify_record(&bytes_a, &dispatch) else {
            prop_assert!(false, "rec_a verify failed");
            return Ok(());
        };
        let Ok(rec_b) = verify_record(&bytes_b, &dispatch) else {
            prop_assert!(false, "rec_b verify failed");
            return Ok(());
        };

        let Ok(view) = rec_a.derive("artifact-json-to-len/v1", |profile, orig| {
            Ok::<(RecordProfile, usize), ()>((profile, orig.len()))
        }) else {
            prop_assert!(false, "derive failed");
            return Ok(());
        };

        prop_assert!(view.derived_from(&rec_a));
        prop_assert!(!view.derived_from(&rec_b));
        prop_assert_eq!(view.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(view.source_digest, *rec_a.digest());
        prop_assert_eq!(view.derivation, "artifact-json-to-len/v1");
        prop_assert_eq!(view.view, (RecordProfile::LegacyArtifactJson, bytes_a.len()));
        prop_assert_eq!(rec_a.original(), bytes_a.as_slice());
    }

    /// Tampering with signed payload bytes after signing causes `verify_record`
    /// to refuse with `OldBytesError::Unverified`.
    #[test]
    fn prop_tampered_legacy_artifact_refused(
        seed in any::<[u8; 32]>(),
        seq in 1u64..=1_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(artifact) = SignedArtifact::sign(
            &key,
            seq,
            "",
            "example.note",
            serde_json::json!({"title": "original-marker"}),
        ) else {
            prop_assert!(false, "sign failed");
            return Ok(());
        };
        let Ok(text) = serde_json::to_string(&artifact) else {
            prop_assert!(false, "to_string failed");
            return Ok(());
        };
        let tampered = text.replace("original-marker", "tampered-marker");
        let res = verify_record(tampered.as_bytes(), &ProfileDispatch::default());
        prop_assert!(matches!(res, Err(OldBytesError::Unverified(_))));
    }

    /// Any payload exceeding `MAX_RECORD_BYTES` is refused with `OldBytesError::TooLarge`.
    #[test]
    fn prop_oversized_bytes_rejected_as_too_large(extra in 1usize..=64) {
        let oversized = vec![b'{'; MAX_RECORD_BYTES + extra];
        let res = verify_record(&oversized, &ProfileDispatch::default());
        prop_assert_eq!(res, Err(OldBytesError::TooLarge));
    }

    /// Empty bytes or inputs prefixed with ASCII whitespace open no known profile
    /// and are refused with `OldBytesError::Profile`.
    #[test]
    fn prop_leading_whitespace_or_empty_rejected_as_profile_error(
        ws in prop::sample::select(vec![b' ', b'\n', b'\t', b'\r']),
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let dispatch = ProfileDispatch::default();
        prop_assert!(matches!(
            verify_record(&[], &dispatch),
            Err(OldBytesError::Profile(_))
        ));

        let mut prefixed = Vec::with_capacity(1 + tail.len());
        prefixed.push(ws);
        prefixed.extend_from_slice(&tail);
        prop_assert!(matches!(
            verify_record(&prefixed, &dispatch),
            Err(OldBytesError::Profile(_))
        ));
    }
}
