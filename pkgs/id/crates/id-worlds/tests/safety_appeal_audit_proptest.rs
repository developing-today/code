//! Property-based tests for `id_worlds::safety_appeal`.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    AppealError, AppealFact, AppealLog, MAX_APPEAL_BYTES, MAX_APPEAL_DETAIL_BYTES, SignedAppeal,
};
use proptest::prelude::*;

fn to_lower_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

proptest! {
    #[test]
    fn signed_appeal_round_trips_and_id_matches_blake3(
        seed in any::<[u8; 32]>(),
        action_hash_bytes in any::<[u8; 32]>(),
        detail in "[a-zA-Z0-9 .,:;!?\\n\\t_-]{0,128}",
        filed_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let action_hash = to_lower_hex(&action_hash_bytes);
        let expected_appellant = to_lower_hex(&key.verifying_key().to_bytes());

        let Ok(signed) = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &key) else {
            return Err(TestCaseError::fail("valid appeal inputs must sign"));
        };

        let expected_id = to_lower_hex(blake3::hash(signed.appeal.as_bytes()).as_bytes());
        prop_assert_eq!(signed.id(), expected_id.clone());
        prop_assert_eq!(signed.id().len(), 64);

        let Ok(verified) = signed.verify() else {
            return Err(TestCaseError::fail("freshly signed appeal must verify"));
        };
        prop_assert_eq!(&verified.appellant, &expected_appellant);
        prop_assert_eq!(&verified.action_hash, &action_hash);
        prop_assert_eq!(&verified.detail, &detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        // AppealFact::appeal succeeds with matching id and rejects mismatched id.
        let fact = AppealFact {
            sequence: 1,
            id: expected_id,
            received_at_ms: filed_at_ms,
            signed: signed.clone(),
        };
        prop_assert_eq!(fact.appeal(), Ok(verified));

        let bad_fact = AppealFact {
            sequence: 1,
            id: "0".repeat(64),
            received_at_ms: filed_at_ms,
            signed,
        };
        if bad_fact.id != bad_fact.signed.id() {
            prop_assert!(matches!(bad_fact.appeal(), Err(AppealError::Malformed(_))));
        }
    }

    #[test]
    fn sign_rejects_bad_action_hash_oversized_detail_and_control_chars(
        seed in any::<[u8; 32]>(),
        action_hash_bytes in any::<[u8; 32]>(),
        filed_at_ms in any::<u64>(),
        bad_ctrl in prop_oneof![Just('\0'), Just('\r'), Just('\x07'), Just('\x1b')],
        extra_bytes in 1_usize..64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let valid_hash = to_lower_hex(&action_hash_bytes);

        // Wrong-length action_hash rejected.
        prop_assert!(matches!(
            SignedAppeal::sign(&valid_hash[..63], "ok", filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));

        // Uppercase hex action_hash rejected (when it contains at least one a..f).
        let upper_hash = valid_hash.to_ascii_uppercase();
        if upper_hash != valid_hash {
            prop_assert!(matches!(
                SignedAppeal::sign(&upper_hash, "ok", filed_at_ms, &key),
                Err(AppealError::Malformed(_))
            ));
        }

        // Oversized detail rejected.
        let too_long = "a".repeat(MAX_APPEAL_DETAIL_BYTES + extra_bytes);
        prop_assert!(matches!(
            SignedAppeal::sign(&valid_hash, &too_long, filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));

        // Disallowed control character rejected.
        let with_ctrl = format!("reason{bad_ctrl}tail");
        prop_assert!(matches!(
            SignedAppeal::sign(&valid_hash, &with_ctrl, filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));
    }

    #[test]
    fn verify_rejects_tampered_signature_or_oversized_envelope(
        seed in any::<[u8; 32]>(),
        action_hash_bytes in any::<[u8; 32]>(),
        detail in "[a-z0-9 ]{0,48}",
        filed_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let valid_hash = to_lower_hex(&action_hash_bytes);
        let Ok(mut signed) = SignedAppeal::sign(&valid_hash, &detail, filed_at_ms, &key) else {
            return Err(TestCaseError::fail("valid appeal must sign"));
        };

        // Flip first hex nibble of signature.
        let replacement = if signed.signature.starts_with('0') { '1' } else { '0' };
        let mut tampered_sig = String::with_capacity(signed.signature.len());
        tampered_sig.push(replacement);
        tampered_sig.push_str(&signed.signature[1..]);
        signed.signature = tampered_sig;
        prop_assert_eq!(signed.verify(), Err(AppealError::Signature));

        // Oversized raw appeal envelope is rejected before JSON parsing.
        let huge = SignedAppeal {
            appeal: " ".repeat(MAX_APPEAL_BYTES + 1),
            signature: "0".repeat(128),
        };
        prop_assert!(matches!(huge.verify(), Err(AppealError::Malformed(_))));
    }

    #[test]
    fn empty_appeal_log_invariants_hold(query_id in "[0-9a-f]{1,64}") {
        let log = AppealLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);
        prop_assert!(log.facts().is_empty());
        prop_assert!(log.get(&query_id).is_none());
    }
}
