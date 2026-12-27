//! Property-based tests for `id_sync::artifact` (Crate Audit 1A, Run 0016).
//!
//! Covers `record_profile` first-byte dispatch, `is_friend_request_id`
//! canonical 32-char lowercase hex validation, `signed_bytes` determinism and
//! empty-`after` omission, and `SignedArtifact` sign/verify/JSON round-trips
//! and tamper rejection.

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    ProfileError, RecordProfile, SignedArtifact, is_friend_request_id, record_profile,
    signed_bytes,
};
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #[test]
    fn record_profile_dispatches_first_byte_cleanly(
        first in any::<u8>(),
        tail in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(first);
        buf.extend_from_slice(&tail);

        let res = record_profile(&buf);
        if first == 0x7b_u8 {
            prop_assert_eq!(res, Ok(RecordProfile::LegacyArtifactJson));
        } else if (0xa0_u8..=0xbb_u8).contains(&first) {
            prop_assert_eq!(res, Ok(RecordProfile::SignedEnvelopeCbor));
        } else {
            prop_assert_eq!(res, Err(ProfileError::Unrecognized(first)));
            if let Err(err) = res {
                prop_assert!(!err.to_string().is_empty());
            }
        }
    }

    #[test]
    fn is_friend_request_id_accepts_only_32_lowercase_hex(
        valid in "[0-9a-f]{32}",
        short in "[0-9a-f]{0,31}",
        long in "[0-9a-f]{33,48}",
        upper in "[0-9a-f]{15}[A-F][0-9a-f]{16}",
        non_hex in "[0-9a-f]{15}[g-z][0-9a-f]{16}",
    ) {
        prop_assert!(is_friend_request_id(&valid));
        prop_assert!(!is_friend_request_id(&short));
        prop_assert!(!is_friend_request_id(&long));
        prop_assert!(!is_friend_request_id(&upper));
        prop_assert!(!is_friend_request_id(&non_hex));
    }

    #[test]
    fn signed_bytes_is_deterministic_and_omits_empty_after(
        author in "[0-9a-f]{64}",
        seq in 1_u64..10_000_u64,
        prev in "[0-9a-f]{0,64}",
        kind in "x-audit-[a-z0-9_]{1,16}",
        payload in "[a-zA-Z0-9 _-]{0,32}",
        after_hash in "[0-9a-f]{64}",
    ) {
        let body = json!({ "msg": payload });
        let b1 = signed_bytes(&author, seq, &prev, &kind, &body, &[])
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let b2 = signed_bytes(&author, seq, &prev, &kind, &body, &[])
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(&b1, &b2);
        prop_assert_eq!(record_profile(&b1), Ok(RecordProfile::LegacyArtifactJson));

        let text_no_after = String::from_utf8(b1)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert!(!text_no_after.contains("\"after\""));

        let b_with_after = signed_bytes(&author, seq, &prev, &kind, &body, &[after_hash])
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let text_with_after = String::from_utf8(b_with_after)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert!(text_with_after.contains("\"after\""));
    }

    #[test]
    fn signed_artifact_unknown_kind_round_trips_and_rejects_tampering(
        seed in any::<[u8; 32]>(),
        seq in 1_u64..1_000_000_u64,
        kind_suffix in "[a-z0-9_]{1,16}",
        note in "[a-zA-Z0-9 _-]{0,40}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let kind = format!("x-audit-{kind_suffix}");
        let prev = if seq == 1 {
            String::new()
        } else {
            "0".repeat(64)
        };
        let body = json!({ "note": note });

        let artifact = SignedArtifact::sign(&key, seq, &prev, &kind, body)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert!(artifact.verify().is_ok());
        let parsed = artifact
            .parsed()
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert!(parsed.is_none());

        let encoded = serde_json::to_string(&artifact)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded: SignedArtifact = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(&decoded, &artifact);
        prop_assert!(decoded.verify().is_ok());

        let mut tampered_seq = artifact.clone();
        tampered_seq.seq = seq.saturating_add(1);
        prop_assert!(tampered_seq.verify().is_err());

        let mut tampered_kind = artifact;
        tampered_kind.kind.push('x');
        prop_assert!(tampered_kind.verify().is_err());
    }

    #[test]
    fn signed_artifact_rejects_zero_seq(seed in any::<[u8; 32]>()) {
        let key = SigningKey::from_bytes(&seed);
        let res = SignedArtifact::sign(&key, 0, "", "x-audit-zero", json!({}));
        prop_assert!(res.is_err());
    }
}

#[test]
fn record_profile_reports_empty_slice() {
    let err = record_profile(&[]);
    assert_eq!(err, Err(ProfileError::Empty));
    if let Err(e) = err {
        assert!(!e.to_string().is_empty());
    }
}
