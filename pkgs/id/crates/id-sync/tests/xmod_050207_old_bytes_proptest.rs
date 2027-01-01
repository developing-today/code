//! Property-based tests for `id_sync::old_bytes` (Refs #22976).
//!
//! Exercises the old-bytes import contract (`verify_record`, `VerifiedRecord`,
//! `DerivedView`, `OldBytesError`, and `MAX_RECORD_BYTES`) across arbitrary
//! Ed25519 keys, legacy JSON artifacts, tampered payloads, truncated inputs,
//! unrecognized leading bytes, malformed CBOR map heads, and oversized inputs.

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{ProfileError, RecordProfile, SignedArtifact};
use id_sync::old_bytes::{
    DerivedView, MAX_RECORD_BYTES, OldBytesError, VerifiedRecord, verify_record,
};
use proptest::prelude::*;

fn build_signed_artifact_bytes(
    key_bytes: [u8; 32],
    kind_suffix: &str,
    title: &str,
    count: u64,
    flag: bool,
) -> Result<Vec<u8>, TestCaseError> {
    let key = SigningKey::from_bytes(&key_bytes);
    let kind = format!("xmod.old_bytes.{kind_suffix}");
    let payload = serde_json::json!({
        "title": title,
        "count": count,
        "flag": flag,
    });
    let artifact = SignedArtifact::sign(&key, 1, "", &kind, payload)
        .map_err(|err| TestCaseError::fail(format!("SignedArtifact::sign failed: {err}")))?;
    serde_json::to_vec(&artifact)
        .map_err(|err| TestCaseError::fail(format!("serde_json::to_vec failed: {err}")))
}

fn assert_verified_invariants(record: &VerifiedRecord, bytes: &[u8]) -> Result<(), TestCaseError> {
    prop_assert_eq!(record.profile(), RecordProfile::LegacyArtifactJson);
    let expected_digest = blake3::hash(bytes);
    prop_assert_eq!(record.digest(), expected_digest.as_bytes());
    prop_assert_eq!(record.original(), bytes);
    Ok(())
}

proptest! {
    #[test]
    fn prop_legacy_artifact_verify_preserves_profile_digest_and_original(
        key_bytes in any::<[u8; 32]>(),
        kind_suffix in "[a-z][a-z0-9_]{0,15}",
        title in "[a-zA-Z0-9 _.-]{0,48}",
        count in any::<u64>(),
        flag in any::<bool>(),
    ) {
        let bytes = build_signed_artifact_bytes(key_bytes, &kind_suffix, &title, count, flag)?;
        let dispatch = ProfileDispatch::default();

        let record = match verify_record(&bytes, &dispatch) {
            Ok(rec) => rec,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "expected valid legacy artifact to verify, got {err}"
                )));
            }
        };
        assert_verified_invariants(&record, &bytes)?;

        let second = match verify_record(&bytes, &dispatch) {
            Ok(rec) => rec,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "re-verification failed: {err}"
                )));
            }
        };
        prop_assert_eq!(record, second);
    }

    #[test]
    fn prop_legacy_artifact_payload_tamper_rejected_as_unverified(
        key_bytes in any::<[u8; 32]>(),
        kind_suffix in "[a-z][a-z0-9_]{0,12}",
        orig_title in "[a-zA-Z0-9]{1,24}",
        tampered_title in "[a-zA-Z0-9]{1,24}",
        count in any::<u64>(),
    ) {
        prop_assume!(orig_title != tampered_title);
        let bytes = build_signed_artifact_bytes(key_bytes, &kind_suffix, &orig_title, count, true)?;

        let mut value: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|err| TestCaseError::fail(format!("json parse failed: {err}")))?;
        // The signed body lives under "body" on current production
        // (SignedArtifact, artifact.rs:119-137: author/seq/prev/kind/
        // body/hash/signature — there is no "payload" field).
        let Some(payload_obj) = value.get_mut("body").and_then(serde_json::Value::as_object_mut) else {
            return Err(TestCaseError::fail("expected JSON object in artifact body"));
        };
        payload_obj.insert("title".to_owned(), serde_json::Value::String(tampered_title));
        let tampered_bytes = serde_json::to_vec(&value)
            .map_err(|err| TestCaseError::fail(format!("json encode failed: {err}")))?;

        let result = verify_record(&tampered_bytes, &ProfileDispatch::default());
        prop_assert!(
            matches!(result, Err(OldBytesError::Unverified(_))),
            "expected OldBytesError::Unverified, got {:?}",
            result
        );
    }

    #[test]
    fn prop_legacy_artifact_truncation_rejected_as_malformed(
        key_bytes in any::<[u8; 32]>(),
        title in "[a-zA-Z0-9]{1,32}",
        cut_ratio in 1usize..=99usize,
    ) {
        let bytes = build_signed_artifact_bytes(key_bytes, "trunc", &title, 7, false)?;
        let cut_len = (bytes.len() * cut_ratio / 100).clamp(1, bytes.len() - 1);
        let truncated = &bytes[..cut_len];

        let result = verify_record(truncated, &ProfileDispatch::default());
        prop_assert!(
            matches!(result, Err(OldBytesError::Malformed(_))),
            "expected OldBytesError::Malformed for truncated legacy JSON, got {:?}",
            result
        );
    }

    #[test]
    fn prop_derived_view_tracks_source_and_propagates_errors(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        title_a in "[a-zA-Z0-9]{1,20}",
        title_b in "[a-zA-Z0-9]{1,20}",
        err_code in any::<u32>(),
    ) {
        prop_assume!(key_a != key_b || title_a != title_b);
        let bytes_a = build_signed_artifact_bytes(key_a, "derive", &title_a, 1, true)?;
        let bytes_b = build_signed_artifact_bytes(key_b, "derive", &title_b, 2, false)?;
        let dispatch = ProfileDispatch::default();

        let rec_a = verify_record(&bytes_a, &dispatch)
            .map_err(|err| TestCaseError::fail(format!("rec_a verify failed: {err}")))?;
        let rec_b = verify_record(&bytes_b, &dispatch)
            .map_err(|err| TestCaseError::fail(format!("rec_b verify failed: {err}")))?;

        let view: DerivedView<usize> = rec_a
            .derive("xmod-old-bytes-len/v1", |profile, raw| -> Result<usize, u32> {
                if profile == RecordProfile::LegacyArtifactJson {
                    Ok(raw.len())
                } else {
                    Err(0)
                }
            })
            .map_err(|code| TestCaseError::fail(format!("unexpected derive error {code}")))?;

        prop_assert!(view.derived_from(&rec_a));
        prop_assert!(!view.derived_from(&rec_b));
        prop_assert_eq!(view.source_digest, *rec_a.digest());
        prop_assert_eq!(view.source_profile, rec_a.profile());
        prop_assert_eq!(view.derivation, "xmod-old-bytes-len/v1");
        prop_assert_eq!(view.view, bytes_a.len());
        prop_assert_eq!(rec_a.original(), bytes_a.as_slice());

        let failed: Result<DerivedView<()>, u32> =
            rec_a.derive("xmod-old-bytes-fail/v1", |_, _| Err(err_code));
        prop_assert_eq!(failed, Err(err_code));
    }

    #[test]
    fn prop_unrecognized_leading_bytes_rejected_as_profile_error(
        first in any::<u8>().prop_filter(
            "must not open legacy JSON or CBOR map",
            |b| *b != b'{' && !(0xa0..=0xbb).contains(b),
        ),
        tail in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        let mut bytes = Vec::with_capacity(1 + tail.len());
        bytes.push(first);
        bytes.extend_from_slice(&tail);

        let result = verify_record(&bytes, &ProfileDispatch::default());
        prop_assert_eq!(
            result,
            Err(OldBytesError::Profile(ProfileError::Unrecognized(first)))
        );
    }

    #[test]
    fn prop_malformed_cbor_map_head_never_verifies(
        head in 0xa0u8..=0xbbu8,
        tail in proptest::collection::vec(any::<u8>(), 0..24),
    ) {
        let mut bytes = Vec::with_capacity(1 + tail.len());
        bytes.push(head);
        bytes.extend_from_slice(&tail);

        let result = verify_record(&bytes, &ProfileDispatch::default());
        prop_assert!(
            matches!(
                result,
                Err(
                    OldBytesError::Malformed(_)
                        | OldBytesError::NotCanonical
                        | OldBytesError::Unverified(_)
                )
            ),
            "random CBOR map head should fail verification under SignedEnvelopeCbor, got {:?}",
            result
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4))]

    #[test]
    fn prop_oversized_records_rejected_before_profile_check(
        lead_byte in any::<u8>(),
        extra in 1usize..=64usize,
    ) {
        let bytes = vec![lead_byte; MAX_RECORD_BYTES + extra];
        let result = verify_record(&bytes, &ProfileDispatch::default());
        prop_assert_eq!(result, Err(OldBytesError::TooLarge));
    }
}

#[test]
fn empty_bytes_and_error_display_invariants() {
    let dispatch = ProfileDispatch::default();
    assert_eq!(
        verify_record(&[], &dispatch),
        Err(OldBytesError::Profile(ProfileError::Empty))
    );
    assert!(
        OldBytesError::TooLarge
            .to_string()
            .contains(&MAX_RECORD_BYTES.to_string())
    );
    assert_eq!(
        OldBytesError::NotCanonical.to_string(),
        "envelope bytes are not canonical"
    );
    assert!(
        OldBytesError::Malformed("bad".to_owned())
            .to_string()
            .contains("bad")
    );
    assert!(
        OldBytesError::Unverified("sig".to_owned())
            .to_string()
            .contains("sig")
    );
}
