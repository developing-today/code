//! Property-based tests for `id_sync::old_bytes` (Refs #22976).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_sync::artifact::{RecordProfile, SignedArtifact};
use id_sync::old_bytes::{MAX_RECORD_BYTES, OldBytesError, verify_record};
use proptest::prelude::*;

fn sign_legacy_artifact_bytes(
    key_bytes: [u8; 32],
    seq: u64,
    prev: &str,
    kind: &str,
    message: &str,
) -> Vec<u8> {
    let key = SigningKey::from_bytes(&key_bytes);
    let artifact = SignedArtifact::sign(
        &key,
        seq,
        prev,
        kind,
        serde_json::json!({ "msg": message }),
    )
    .unwrap();
    serde_json::to_vec(&artifact).unwrap()
}

proptest! {
    #[test]
    fn legacy_artifact_verify_preserves_profile_blake3_digest_and_original_bytes(
        key_bytes in any::<[u8; 32]>(),
        seq in any::<u64>(),
        prev in "[a-f0-9]{0,16}",
        kind in r"[a-z]{1,8}\.[a-z]{1,8}",
        msg in "[a-zA-Z0-9 _-]{0,48}",
    ) {
        let bytes = sign_legacy_artifact_bytes(key_bytes, seq, &prev, &kind, &msg);
        let verified = verify_record(&bytes, &ProfileDispatch::default()).unwrap();

        prop_assert_eq!(verified.profile(), RecordProfile::LegacyArtifactJson);
        let expected_digest = blake3::hash(&bytes);
        prop_assert_eq!(verified.digest(), expected_digest.as_bytes());
        prop_assert_eq!(verified.original(), bytes.as_slice());
    }

    #[test]
    fn derived_view_tracks_source_record_and_rejects_mismatched_records(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        msg_a in "[a-z]{1,24}",
        suffix in "[0-9]{1,8}",
    ) {
        let msg_b = format!("{msg_a}-{suffix}");
        let bytes_a = sign_legacy_artifact_bytes(key_a, 1, "", "example.note", &msg_a);
        let bytes_b = sign_legacy_artifact_bytes(key_b, 2, "", "example.note", &msg_b);

        let rec_a = verify_record(&bytes_a, &ProfileDispatch::default()).unwrap();
        let rec_b = verify_record(&bytes_b, &ProfileDispatch::default()).unwrap();

        let view = rec_a
            .derive("audit-json-extract/v1", |profile, original| -> Result<usize, ()> {
                if profile == RecordProfile::LegacyArtifactJson {
                    Ok(original.len())
                } else {
                    Err(())
                }
            })
            .unwrap();

        prop_assert!(view.derived_from(&rec_a));
        prop_assert!(!view.derived_from(&rec_b));
        prop_assert_eq!(view.source_profile, RecordProfile::LegacyArtifactJson);
        prop_assert_eq!(view.source_digest, *rec_a.digest());
        prop_assert_eq!(view.derivation, "audit-json-extract/v1");
        prop_assert_eq!(view.view, bytes_a.len());
        prop_assert_eq!(rec_a.original(), bytes_a.as_slice());
    }

    #[test]
    fn tampered_payload_in_legacy_artifact_is_rejected_as_unverified(
        key_bytes in any::<[u8; 32]>(),
        seq in any::<u64>(),
        tag in "[a-z]{4,12}",
    ) {
        let original_msg = format!("ORIG_{tag}");
        let mutated_msg = format!("MUTA_{tag}");
        let bytes = sign_legacy_artifact_bytes(key_bytes, seq, "", "example.note", &original_msg);
        let text = String::from_utf8(bytes).unwrap();
        let tampered = text.replacen(&original_msg, &mutated_msg, 1);

        let err = verify_record(tampered.as_bytes(), &ProfileDispatch::default()).unwrap_err();
        prop_assert!(matches!(err, OldBytesError::Unverified(_)));
    }

    #[test]
    fn oversized_input_rejected_before_profile_sniffer(
        extra in 1usize..=64,
        fill in any::<u8>(),
    ) {
        let buf = vec![fill; MAX_RECORD_BYTES + extra];
        let err = verify_record(&buf, &ProfileDispatch::default()).unwrap_err();
        prop_assert_eq!(err, OldBytesError::TooLarge);
    }

    #[test]
    fn leading_whitespace_or_empty_rejected_as_profile_error(
        ws in prop_oneof![Just(b' '), Just(b'\t'), Just(b'\n'), Just(b'\r')],
        tail in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assert!(matches!(
            verify_record(&[], &ProfileDispatch::default()),
            Err(OldBytesError::Profile(_))
        ));

        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(ws);
        buf.extend_from_slice(&tail);
        let err = verify_record(&buf, &ProfileDispatch::default()).unwrap_err();
        prop_assert!(matches!(err, OldBytesError::Profile(_)));
    }

    #[test]
    fn truncated_legacy_artifact_rejected_as_malformed(
        key_bytes in any::<[u8; 32]>(),
        cut_ratio in 1usize..=9,
    ) {
        let mut bytes = sign_legacy_artifact_bytes(key_bytes, 1, "", "example.note", "payload");
        let new_len = (bytes.len() * cut_ratio / 10).max(1).min(bytes.len() - 1);
        bytes.truncate(new_len);

        let err = verify_record(&bytes, &ProfileDispatch::default()).unwrap_err();
        prop_assert!(matches!(err, OldBytesError::Malformed(_)));
    }
}
