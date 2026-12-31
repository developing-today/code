//! Property-based tests for `id_sync::old_bytes` (old-bytes import contract:
//! profile-first verification, exact-bytes BLAKE3 digesting, derived views,
//! and size/tamper/truncation/profile refusal paths).
//!
//! Refs #22976

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{ProfileError, RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn sign_legacy_bytes(
    seed: [u8; 32],
    seq: u64,
    kind: &str,
    payload: serde_json::Value,
    pretty: bool,
) -> Result<Vec<u8>, String> {
    let key = SigningKey::from_bytes(&seed);
    let artifact = SignedArtifact::sign(&key, seq, "", kind, payload)
        .map_err(|err| format!("SignedArtifact::sign failed: {err}"))?;
    if pretty {
        serde_json::to_vec_pretty(&artifact)
            .map_err(|err| format!("to_vec_pretty failed: {err}"))
    } else {
        serde_json::to_vec(&artifact).map_err(|err| format!("to_vec failed: {err}"))
    }
}

#[test]
fn oversized_record_is_refused_with_too_large() {
    let oversized = vec![b'{'; MAX_RECORD_BYTES + 1];
    let err = verify_record(&oversized, &ProfileDispatch::default());
    assert_eq!(err, Err(OldBytesError::TooLarge));
    assert!(OldBytesError::TooLarge.to_string().contains(&MAX_RECORD_BYTES.to_string()));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn legacy_artifact_verifies_preserves_original_and_blake3_digest(
        seed in arb_seed(),
        seq in 1u64..=10_000,
        kind in "[a-z]{1,8}\\.[a-z]{1,8}",
        title in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let Ok(bytes) = sign_legacy_bytes(
            seed,
            seq,
            &kind,
            serde_json::json!({ "title": title }),
            false,
        ) else {
            return Err(TestCaseError::fail("failed to sign legacy artifact"));
        };

        let Ok(record) = verify_record(&bytes, &ProfileDispatch::default()) else {
            return Err(TestCaseError::fail("valid legacy artifact failed verify_record"));
        };

        prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(record.digest(), blake3::hash(&bytes).as_bytes());
        prop_assert_eq!(record.original(), bytes.as_slice());
    }

    #[test]
    fn derived_views_bind_source_digest_profile_and_propagate_errors(
        seed_a in arb_seed(),
        seed_b in arb_seed(),
        seq_a in 1u64..=5_000,
        seq_b in 5_001u64..=10_000,
        note_a in "[a-z]{1,16}",
        note_b in "[a-z]{1,16}",
    ) {
        let Ok(bytes_a) = sign_legacy_bytes(
            seed_a,
            seq_a,
            "example.note",
            serde_json::json!({ "body": note_a }),
            false,
        ) else {
            return Err(TestCaseError::fail("failed to sign artifact A"));
        };
        let Ok(bytes_b) = sign_legacy_bytes(
            seed_b,
            seq_b,
            "example.note",
            serde_json::json!({ "body": note_b }),
            false,
        ) else {
            return Err(TestCaseError::fail("failed to sign artifact B"));
        };

        let Ok(rec_a) = verify_record(&bytes_a, &ProfileDispatch::default()) else {
            return Err(TestCaseError::fail("verify_record failed for A"));
        };
        let Ok(rec_b) = verify_record(&bytes_b, &ProfileDispatch::default()) else {
            return Err(TestCaseError::fail("verify_record failed for B"));
        };

        let Ok(view_a) = rec_a.derive("test-len/v1", |profile, original| {
            Ok::<(RecordProfile, usize), &'static str>((profile, original.len()))
        }) else {
            return Err(TestCaseError::fail("derive unexpectedly failed"));
        };

        prop_assert!(view_a.derived_from(&rec_a));
        prop_assert!(!view_a.derived_from(&rec_b));
        prop_assert_eq!(view_a.source_digest, *rec_a.digest());
        prop_assert_eq!(view_a.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(view_a.derivation, "test-len/v1");
        prop_assert_eq!(view_a.view, (RecordProfile::LegacyArtifactJson, bytes_a.len()));

        let err_view = rec_a.derive("failing/v1", |_, _| Err::<(), &'static str>("boom"));
        prop_assert_eq!(err_view, Err("boom"));
        prop_assert_eq!(rec_a.original(), bytes_a.as_slice());
    }

    #[test]
    fn compact_and_pretty_legacy_json_both_verify_with_distinct_digests(
        seed in arb_seed(),
        seq in 1u64..=10_000,
        msg in "[a-z0-9]{1,24}",
    ) {
        let Ok(compact) = sign_legacy_bytes(
            seed,
            seq,
            "example.item",
            serde_json::json!({ "msg": msg }),
            false,
        ) else {
            return Err(TestCaseError::fail("compact sign failed"));
        };
        let Ok(pretty) = sign_legacy_bytes(
            seed,
            seq,
            "example.item",
            serde_json::json!({ "msg": msg }),
            true,
        ) else {
            return Err(TestCaseError::fail("pretty sign failed"));
        };
        prop_assert_ne!(&compact, &pretty);

        let Ok(rec_compact) = verify_record(&compact, &ProfileDispatch::default()) else {
            return Err(TestCaseError::fail("compact verify failed"));
        };
        let Ok(rec_pretty) = verify_record(&pretty, &ProfileDispatch::default()) else {
            return Err(TestCaseError::fail("pretty verify failed"));
        };

        prop_assert_ne!(rec_compact.digest(), rec_pretty.digest());
        prop_assert_eq!(rec_compact.original(), compact.as_slice());
        prop_assert_eq!(rec_pretty.original(), pretty.as_slice());

        let Ok(view) = rec_compact.derive("identity/v1", |_, orig| Ok::<usize, ()>(orig.len())) else {
            return Err(TestCaseError::fail("derive failed"));
        };
        prop_assert!(view.derived_from(&rec_compact));
        prop_assert!(!view.derived_from(&rec_pretty));
    }

    #[test]
    fn tampered_legacy_artifact_body_is_refused_as_unverified(
        seed in arb_seed(),
        seq in 1u64..=10_000,
        suffix in "[a-z]{1,12}",
    ) {
        let original_marker = format!("ORIGINAL_{suffix}");
        let tampered_marker = format!("TAMPERED_{suffix}");
        let Ok(bytes) = sign_legacy_bytes(
            seed,
            seq,
            "example.note",
            serde_json::json!({ "body": original_marker }),
            false,
        ) else {
            return Err(TestCaseError::fail("sign failed"));
        };
        let Ok(text) = String::from_utf8(bytes) else {
            return Err(TestCaseError::fail("serialized JSON was not UTF-8"));
        };
        let tampered = text.replacen(&original_marker, &tampered_marker, 1);
        let res = verify_record(tampered.as_bytes(), &ProfileDispatch::default());
        prop_assert!(matches!(res, Err(OldBytesError::Unverified(_))));
    }

    #[test]
    fn truncated_legacy_json_is_refused_as_malformed(
        seed in arb_seed(),
        seq in 1u64..=10_000,
        cut_ratio in 1usize..=99,
    ) {
        let Ok(bytes) = sign_legacy_bytes(
            seed,
            seq,
            "example.note",
            serde_json::json!({ "k": "value" }),
            false,
        ) else {
            return Err(TestCaseError::fail("sign failed"));
        };
        let cut = ((bytes.len() - 1) * cut_ratio / 100).max(1);
        let res = verify_record(&bytes[..cut], &ProfileDispatch::default());
        prop_assert!(matches!(res, Err(OldBytesError::Malformed(_))));
    }

    #[test]
    fn unrecognized_first_byte_and_random_cbor_map_headers_are_refused(
        first in any::<u8>(),
        tail in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let dispatch = ProfileDispatch::default();

        // Empty slice always fails with Profile(Empty).
        prop_assert_eq!(
            verify_record(&[], &dispatch),
            Err(OldBytesError::Profile(ProfileError::Empty))
        );

        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(first);
        buf.extend_from_slice(&tail);

        if first != b'{' && !(0xa0..=0xbb).contains(&first) {
            prop_assert_eq!(
                verify_record(&buf, &dispatch),
                Err(OldBytesError::Profile(ProfileError::Unrecognized(first)))
            );
        } else if (0xa0..=0xbb).contains(&first) {
            // Random CBOR map bytes must never pass verification.
            let res = verify_record(&buf, &dispatch);
            prop_assert!(matches!(
                res,
                Err(OldBytesError::Malformed(_))
                    | Err(OldBytesError::NotCanonical)
                    | Err(OldBytesError::Unverified(_))
            ));
        }
    }
}
