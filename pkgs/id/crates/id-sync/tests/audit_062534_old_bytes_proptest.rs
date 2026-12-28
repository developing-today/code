//! Property-based tests for `id_sync::old_bytes`.
//!
//! Covers `verify_record` profile detection, exact-byte preservation, BLAKE3 digest
//! matching, `VerifiedRecord::derive` provenance (`derived_from`), tamper rejection,
//! `MAX_RECORD_BYTES` contract, and panic-free handling of arbitrary input bytes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

proptest! {
    #[test]
    fn legacy_artifact_verifies_preserves_bytes_and_derives_with_provenance(
        seed in any::<[u8; 32]>(),
        seq in any::<u64>(),
        kind in "[a-z][a-z0-9.]{1,16}",
        title in "[a-zA-Z0-9 _-]{0,32}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let artifact = SignedArtifact::sign(
            &key,
            seq,
            "",
            &kind,
            serde_json::json!({ "title": title }),
        )
        .unwrap();
        let bytes = serde_json::to_vec(&artifact).unwrap();
        prop_assert!(bytes.len() <= MAX_RECORD_BYTES);

        let record = verify_record(&bytes, &ProfileDispatch::default()).unwrap();
        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        let derived = record
            .derive("audit-062534-view/v1", |profile, raw| {
                Ok::<(RecordProfile, usize), ()>((profile, raw.len()))
            })
            .unwrap();
        prop_assert!(derived.derived_from(&record));
        prop_assert_eq!(derived.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(derived.source_digest, *record.digest());
        prop_assert_eq!(derived.view, (RecordProfile::LegacyArtifactJson, bytes.len()));
    }

    #[test]
    fn tampered_legacy_artifact_is_rejected(
        seed in any::<[u8; 32]>(),
        seq in any::<u64>(),
        title in "[a-z]{4,16}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let artifact = SignedArtifact::sign(
            &key,
            seq,
            "",
            "example.note",
            serde_json::json!({ "title": title }),
        )
        .unwrap();
        let mut bytes = serde_json::to_vec(&artifact).unwrap();

        // Flip a character inside the JSON title value while keeping valid JSON syntax
        if let Some(pos) = bytes.windows(4).position(|w| w == b"note") {
            bytes[pos] = b'x';
            let res = verify_record(&bytes, &ProfileDispatch::default());
            prop_assert!(res.is_err());
        }
    }

    #[test]
    fn arbitrary_bytes_never_panic_and_empty_rejected(
        raw in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let dispatch = ProfileDispatch::default();
        let _ = verify_record(&raw, &dispatch);
        prop_assert!(verify_record(&[], &dispatch).is_err());
        prop_assert!(!format!("{}", OldBytesError::TooLarge).is_empty(), "TooLarge display must be non-empty");
    }
}
