//! Property-based tests for `id_sync::old_bytes` (#22976, #4406).

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

fn build_signed_artifact_bytes(
    seed: [u8; 32],
    seq: u64,
    kind: &str,
    title: &str,
) -> Option<Vec<u8>> {
    let key = SigningKey::from_bytes(&seed);
    let artifact = SignedArtifact::sign(
        &key,
        seq,
        "",
        kind,
        serde_json::json!({ "title": title }),
    )
    .ok()?;
    serde_json::to_vec(&artifact).ok()
}

#[test]
fn verify_record_rejects_bytes_over_max_record_bytes() {
    let oversized = vec![b'{'; MAX_RECORD_BYTES.saturating_add(1)];
    let result = verify_record(&oversized, &ProfileDispatch::default());
    assert_eq!(result, Err(OldBytesError::TooLarge));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_legacy_artifact_verify_record_preserves_bytes_digest_and_profile(
        seed in any::<[u8; 32]>(),
        seq in 1u64..=1_000_000u64,
        kind_suffix in "[a-z0-9]{1,12}",
        title in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let kind = format!("example.{kind_suffix}");
        let Some(bytes) = build_signed_artifact_bytes(seed, seq, &kind, &title) else {
            prop_assert!(false, "SignedArtifact::sign + serialize must succeed");
            return Ok(());
        };
        let dispatch = ProfileDispatch::default();
        let Ok(record) = verify_record(&bytes, &dispatch) else {
            prop_assert!(false, "valid legacy artifact bytes must verify");
            return Ok(());
        };

        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(record.digest(), expected_digest.as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());
    }

    #[test]
    fn proptest_derived_view_tracks_source_record_and_rejects_other_records(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seq_a in 1u64..=100_000u64,
        seq_delta in 1u64..=100_000u64,
        title in "[a-z0-9]{1,20}",
    ) {
        let seq_b = seq_a.saturating_add(seq_delta);
        let Some(bytes_a) = build_signed_artifact_bytes(seed_a, seq_a, "example.note", &title) else {
            prop_assert!(false, "artifact A must build");
            return Ok(());
        };
        let Some(bytes_b) = build_signed_artifact_bytes(seed_b, seq_b, "example.note", &title) else {
            prop_assert!(false, "artifact B must build");
            return Ok(());
        };
        let dispatch = ProfileDispatch::default();
        let Ok(record_a) = verify_record(&bytes_a, &dispatch) else {
            prop_assert!(false, "record A must verify");
            return Ok(());
        };
        let Ok(record_b) = verify_record(&bytes_b, &dispatch) else {
            prop_assert!(false, "record B must verify");
            return Ok(());
        };

        let Ok(view) = record_a.derive("r145-test-view/v1", |profile, raw| {
            Ok::<(RecordProfile, usize), ()>((profile, raw.len()))
        }) else {
            prop_assert!(false, "infallible derivation must succeed");
            return Ok(());
        };

        prop_assert!(view.derived_from(&record_a));
        prop_assert_eq!(view.source_digest, *record_a.digest());
        prop_assert_eq!(view.source_profile, record_a.profile());
        prop_assert_eq!(view.derivation, "r145-test-view/v1");
        prop_assert_eq!(view.view, (RecordProfile::LegacyArtifactJson, bytes_a.len()));
        if record_a.digest() != record_b.digest() {
            prop_assert!(!view.derived_from(&record_b));
        }
    }

    #[test]
    fn proptest_verify_record_rejects_tampered_legacy_artifact_and_arbitrary_bytes_never_panic(
        seed in any::<[u8; 32]>(),
        seq in 1u64..=100_000u64,
        title_suffix in "[a-z0-9]{1,16}",
        noise in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let dispatch = ProfileDispatch::default();
        // Arbitrary malformed inputs must never panic.
        let _ = verify_record(&noise, &dispatch);

        let title = format!("alpha-{title_suffix}");
        let Some(bytes) = build_signed_artifact_bytes(seed, seq, "example.note", &title) else {
            prop_assert!(false, "artifact must build");
            return Ok(());
        };
        let Ok(mut json_text) = String::from_utf8(bytes) else {
            prop_assert!(false, "serialized JSON must be UTF-8");
            return Ok(());
        };
        json_text = json_text.replacen("alpha-", "omega-", 1);
        let tampered = json_text.into_bytes();
        let result = verify_record(&tampered, &dispatch);
        prop_assert!(matches!(result, Err(OldBytesError::Unverified(_))));
    }
}
