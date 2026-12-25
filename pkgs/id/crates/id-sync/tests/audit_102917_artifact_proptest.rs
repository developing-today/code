//! Property-based tests for `id_sync::artifact` profile dispatch,
//! friend-request ID validation, `signed_bytes` framing, and `SignedArtifact`
//! signing/verification invariants (Run 78 audit, seed `c05219f999046e37`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    LEGACY_PROFILE, ProfileError, RecordProfile, SignedArtifact, is_friend_request_id,
    record_profile, signed_bytes,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_record_profile_disjoint_leading_byte_dispatch(
        tail in prop::collection::vec(any::<u8>(), 0..32),
        first in any::<u8>(),
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));
        prop_assert!(!ProfileError::Empty.to_string().is_empty());

        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(first);
        buf.extend_from_slice(&tail);

        let result = record_profile(&buf);
        match first {
            b'{' => prop_assert_eq!(result, Ok(RecordProfile::LegacyArtifactJson)),
            0xa0..=0xbb => prop_assert_eq!(result, Ok(RecordProfile::SignedEnvelopeCbor)),
            other => {
                prop_assert_eq!(result, Err(ProfileError::Unrecognized(other)));
                prop_assert!(!ProfileError::Unrecognized(other).to_string().is_empty());
            }
        }
    }

    #[test]
    fn prop_is_friend_request_id_matches_exact_32_lowercase_hex(
        hex32 in "[0-9a-f]{32}",
        arbitrary in ".*",
    ) {
        prop_assert!(is_friend_request_id(&hex32));
        prop_assert!(!is_friend_request_id(&hex32.to_ascii_uppercase()) || hex32.chars().all(|c| c.is_ascii_digit()));

        let expected = arbitrary.len() == 32
            && arbitrary
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        prop_assert_eq!(is_friend_request_id(&arbitrary), expected);
    }

    #[test]
    fn prop_signed_bytes_determinism_and_after_omission(
        author in "[0-9a-f]{64}",
        seq in 1_u64..10_000,
        prev in "[0-9a-f]{0,64}",
        kind in "[a-z_]{1,16}",
        note in "[a-zA-Z0-9 _-]{0,32}",
        after in prop::collection::vec("[0-9a-f]{64}", 0..4),
    ) {
        prop_assert_eq!(LEGACY_PROFILE, "id-artifact-serde-json/v1");
        let body = serde_json::json!({ "note": note });
        let bytes1 = signed_bytes(&author, seq, &prev, &kind, &body, &after).unwrap();
        let bytes2 = signed_bytes(&author, seq, &prev, &kind, &body, &after).unwrap();
        prop_assert_eq!(&bytes1, &bytes2);
        prop_assert_eq!(record_profile(&bytes1), Ok(RecordProfile::LegacyArtifactJson));

        let parsed: serde_json::Value = serde_json::from_slice(&bytes1).unwrap();
        let has_after = parsed.get("after").is_some();
        prop_assert_eq!(has_after, !after.is_empty());
    }

    #[test]
    fn prop_signed_artifact_sign_verify_roundtrip_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        msg in "[a-zA-Z0-9 _-]{0,48}",
        custom_kind in "x_[a-z]{1,12}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let body = serde_json::json!({ "msg": msg });

        // seq 0 is always refused.
        prop_assert!(SignedArtifact::sign(&key, 0, "", &custom_kind, body.clone()).is_err());

        let artifact = SignedArtifact::sign(&key, 1, "", &custom_kind, body).unwrap();
        prop_assert!(artifact.verify().is_ok());
        prop_assert_eq!(artifact.parsed().unwrap(), None);

        // JSON round-trip preserves signature verification.
        let json = serde_json::to_vec(&artifact).unwrap();
        prop_assert_eq!(record_profile(&json), Ok(RecordProfile::LegacyArtifactJson));
        let decoded: SignedArtifact = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(decoded, artifact.clone());
        prop_assert!(decoded.verify().is_ok());

        // Tampering with seq or kind invalidates verification.
        let mut tampered_seq = artifact.clone();
        tampered_seq.seq = 2;
        prop_assert!(tampered_seq.verify().is_err());

        let mut tampered_kind = artifact;
        tampered_kind.kind.push('z');
        prop_assert!(tampered_kind.verify().is_err());
    }
}
