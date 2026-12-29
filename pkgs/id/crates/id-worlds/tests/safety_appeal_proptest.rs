//! Property-based tests for `id_worlds::safety_appeal`.

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    APPEAL_DOMAIN, APPEALS_FILE, AppealError, AppealFact, AppealLog, MAX_APPEAL_BYTES,
    MAX_APPEAL_DETAIL_BYTES, SignedAppeal,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn arb_safe_detail() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,;:!?_\\-\\n\\t]{0,120}"
}

proptest! {
    #[test]
    fn sign_verify_id_and_fact_roundtrip(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        action_bytes in any::<[u8; 32]>(),
        detail in arb_safe_detail(),
        filed_at_ms in any::<u64>(),
        received_at_ms in any::<u64>(),
    ) {
        prop_assume!(key_seed != other_seed);
        prop_assert!(!APPEAL_DOMAIN.is_empty());
        prop_assert_eq!(APPEALS_FILE, "appeals.jsonl");
        prop_assert!(MAX_APPEAL_BYTES >= MAX_APPEAL_DETAIL_BYTES);

        let key = SigningKey::from_bytes(&key_seed);
        let action_hash = encode_hex_lower(&action_bytes);

        let signed = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &key)
            .map_err(|e| TestCaseError::fail(format!("sign failed: {e}")))?;

        let verified = signed
            .verify()
            .map_err(|e| TestCaseError::fail(format!("verify failed: {e}")))?;
        prop_assert_eq!(verified.action_hash.as_str(), action_hash.as_str());
        prop_assert_eq!(verified.detail.as_str(), detail.as_str());
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        let expected_id = encode_hex_lower(blake3::hash(signed.appeal.as_bytes()).as_bytes());
        prop_assert_eq!(signed.id(), expected_id);

        // Tampering with signature must fail verification.
        let mut tampered_sig = signed.clone();
        let flipped_first = if tampered_sig.signature.starts_with('0') { '1' } else { '0' };
        tampered_sig.signature.replace_range(0..1, &flipped_first.to_string());
        prop_assert_eq!(tampered_sig.verify(), Err(AppealError::Signature));

        // Substituting a different signer's signature must fail verification.
        let other_key = SigningKey::from_bytes(&other_seed);
        let other_signed = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &other_key)
            .map_err(|e| TestCaseError::fail(format!("other sign failed: {e}")))?;
        let swapped = SignedAppeal {
            appeal: signed.appeal.clone(),
            signature: other_signed.signature,
        };
        prop_assert_eq!(swapped.verify(), Err(AppealError::Signature));

        // AppealFact verifies when id matches and rejects mismatched id.
        let fact = AppealFact {
            sequence: 1,
            id: signed.id(),
            received_at_ms,
            signed: signed.clone(),
        };
        let fact_appeal = fact
            .appeal()
            .map_err(|e| TestCaseError::fail(format!("fact.appeal() failed: {e}")))?;
        prop_assert_eq!(fact_appeal, verified);

        let mut bad_fact = fact;
        bad_fact.id = "0".repeat(64);
        if bad_fact.id == signed.id() {
            bad_fact.id = "1".repeat(64);
        }
        prop_assert!(matches!(bad_fact.appeal(), Err(AppealError::Malformed(_))));
    }

    #[test]
    fn sign_rejects_invalid_hash_oversized_detail_and_control_chars(
        key_seed in any::<[u8; 32]>(),
        bad_hash in "[A-F0-9]{1,63}|[A-F]{64}|[^0-9a-f]{1,12}",
        action_bytes in any::<[u8; 32]>(),
        extra_len in 1usize..=64,
        ctrl_byte in prop_oneof![Just('\0'), Just('\x07'), Just('\x1b')],
        filed_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        prop_assert!(matches!(
            SignedAppeal::sign(&bad_hash, "valid detail", filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));

        let good_hash = encode_hex_lower(&action_bytes);
        let oversized = "a".repeat(MAX_APPEAL_DETAIL_BYTES.saturating_add(extra_len));
        prop_assert!(matches!(
            SignedAppeal::sign(&good_hash, &oversized, filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));

        let with_ctrl = format!("reason {ctrl_byte} end");
        prop_assert!(matches!(
            SignedAppeal::sign(&good_hash, &with_ctrl, filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));
    }

    #[test]
    fn appeal_log_load_handles_empty_dir_and_rejects_corrupt_file(
        garbage in "[a-zA-Z0-9]{1,32}",
    ) {
        let dir = TempDir::new()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let log = AppealLog::load(dir.path())
            .map_err(|e| TestCaseError::fail(format!("empty load failed: {e}")))?;
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);

        std::fs::write(dir.path().join(APPEALS_FILE), format!("{garbage}\n"))
            .map_err(|e| TestCaseError::fail(format!("write corrupt log failed: {e}")))?;
        prop_assert!(matches!(
            AppealLog::load(dir.path()),
            Err(AppealError::Malformed(_))
        ));
    }
}
