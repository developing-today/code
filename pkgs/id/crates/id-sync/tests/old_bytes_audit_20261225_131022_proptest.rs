//! Property-based invariants for `id_sync::old_bytes` (IDEA-0175, Refs #22976, #4406, #20785).
//!
//! Covers legacy JSON signed-artifact verification, BLAKE3 digest and verbatim
//! byte preservation, `DerivedView::derived_from` provenance checks, profile
//! dispatch error boundaries, `MAX_RECORD_BYTES` ceiling enforcement, and
//! tampered/truncated byte rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{ProfileError, RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

fn kind_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "example.note".to_owned(),
        "example.bookmark".to_owned(),
        "example.comment".to_owned(),
        "example.record".to_owned(),
    ])
}

proptest! {
    #[test]
    fn signed_legacy_artifact_verifies_preserves_bytes_and_tracks_derivation(
        key_seed in any::<[u8; 32]>(),
        kind in kind_strategy(),
        title in "[a-zA-Z0-9 _-]{1,48}",
        count in 0u64..=10_000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let artifact = SignedArtifact::sign(
            &key,
            1,
            "",
            &kind,
            serde_json::json!({ "title": title, "count": count }),
        )
        .unwrap();
        let bytes = serde_json::to_vec(&artifact).unwrap();

        let dispatch = ProfileDispatch::default();
        let record = verify_record(&bytes, &dispatch).unwrap();
        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let bytes_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), bytes_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());

        let view = record
            .derive("artifact-json-to-value/v1", |profile, raw| {
                if profile != RecordProfile::LegacyArtifactJson {
                    return Err("unexpected profile");
                }
                serde_json::from_slice::<serde_json::Value>(raw).map_err(|_| "parse")
            })
            .unwrap();
        prop_assert!(view.derived_from(&record));
        prop_assert_eq!(view.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(view.source_digest, *record.digest());
        prop_assert_eq!(view.derivation, "artifact-json-to-value/v1");
        prop_assert_eq!(record.original(), bytes.as_slice());

        // Derivation errors propagate cleanly without altering the record.
        let err_res: Result<_, &'static str> =
            record.derive("failing-derivation/v1", |_, _| Err::<(), _>("boom"));
        prop_assert_eq!(err_res, Err("boom"));
        prop_assert_eq!(record.original(), bytes.as_slice());
    }

    #[test]
    fn derived_view_rejects_different_verified_record(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        title_a in "[a-z]{3,16}",
        title_b in "[a-z]{3,16}",
    ) {
        prop_assume!(seed_a != seed_b || title_a != title_b);
        let dispatch = ProfileDispatch::default();

        let bytes_a = serde_json::to_vec(
            &SignedArtifact::sign(
                &SigningKey::from_bytes(&seed_a),
                1,
                "",
                "example.note",
                serde_json::json!({ "title": title_a }),
            )
            .unwrap(),
        )
        .unwrap();
        let bytes_b = serde_json::to_vec(
            &SignedArtifact::sign(
                &SigningKey::from_bytes(&seed_b),
                1,
                "",
                "example.note",
                serde_json::json!({ "title": title_b }),
            )
            .unwrap(),
        )
        .unwrap();

        let rec_a = verify_record(&bytes_a, &dispatch).unwrap();
        let rec_b = verify_record(&bytes_b, &dispatch).unwrap();
        prop_assert_ne!(rec_a.digest(), rec_b.digest());

        let view_a = rec_a
            .derive::<usize, ()>("len/v1", |_, raw| Ok(raw.len()))
            .unwrap();
        prop_assert!(view_a.derived_from(&rec_a));
        prop_assert!(!view_a.derived_from(&rec_b));
    }

    #[test]
    fn unrecognized_leading_bytes_fail_with_profile_error(
        first in any::<u8>().prop_filter("neither JSON object nor CBOR map", |b| {
            *b != b'{' && !(0xa0..=0xbb).contains(b)
        }),
        tail in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let mut bytes = Vec::with_capacity(1 + tail.len());
        bytes.push(first);
        bytes.extend_from_slice(&tail);
        let res = verify_record(&bytes, &ProfileDispatch::default());
        prop_assert_eq!(res, Err(OldBytesError::Profile(ProfileError::Unrecognized(first))));
    }

    #[test]
    fn truncated_json_artifact_fails_as_malformed(
        key_seed in any::<[u8; 32]>(),
        cut_ratio in 1usize..=9,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let bytes = serde_json::to_vec(
            &SignedArtifact::sign(
                &key,
                1,
                "",
                "example.note",
                serde_json::json!({ "title": "truncate-me" }),
            )
            .unwrap(),
        )
        .unwrap();
        let cut = (bytes.len() * cut_ratio / 10).max(1).min(bytes.len() - 1);
        let res = verify_record(&bytes[..cut], &ProfileDispatch::default());
        prop_assert!(matches!(res, Err(OldBytesError::Malformed(_))));
    }

    #[test]
    fn tampered_payload_fails_with_unverified(
        key_seed in any::<[u8; 32]>(),
        orig in "[a-z]{4,12}",
        mutated in "[A-Z]{4,12}",
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let bytes = serde_json::to_vec(
            &SignedArtifact::sign(
                &key,
                1,
                "",
                "example.note",
                serde_json::json!({ "marker": orig }),
            )
            .unwrap(),
        )
        .unwrap();
        let text = String::from_utf8(bytes).unwrap();
        let tampered = text.replacen(&orig, &mutated, 1);
        prop_assert_ne!(text, tampered.clone());
        let res = verify_record(tampered.as_bytes(), &ProfileDispatch::default());
        prop_assert!(matches!(res, Err(OldBytesError::Unverified(_))));
    }
}

#[test]
fn empty_and_oversized_inputs_are_refused() {
    let dispatch = ProfileDispatch::default();
    assert_eq!(
        verify_record(&[], &dispatch),
        Err(OldBytesError::Profile(ProfileError::Empty))
    );

    let oversized = vec![b'{'; MAX_RECORD_BYTES + 1];
    assert_eq!(
        verify_record(&oversized, &dispatch),
        Err(OldBytesError::TooLarge)
    );
}
