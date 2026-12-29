//! Deep property-based invariants for `id_worlds::safety_appeal`:
//! `SignedAppeal::{sign, verify, id}` round-trip, tamper/wrong-key rejection,
//! detail-length and control-character validation, `AppealLog` empty-state
//! invariants, and `#[serde(deny_unknown_fields)]` enforcement.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/safety_appeal.rs`.
//! Refs #20785.

#![allow(missing_docs)]

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    APPEAL_DOMAIN, APPEALS_FILE, Appeal, AppealError, AppealLog, MAX_APPEAL_BYTES,
    MAX_APPEAL_DETAIL_BYTES, SignedAppeal,
};
use proptest::prelude::*;

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn valid_detail_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,!?\\t\\n_-]{0,160}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn signed_appeal_roundtrip_id_determinism_and_tamper_rejection(
        key_bytes in any::<[u8; 32]>(),
        action_hash in hex64_strategy(),
        detail in valid_detail_strategy(),
        filed_at_ms in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let signed = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &signing_key);
        prop_assert!(signed.is_ok());
        let Ok(signed) = signed else { return Ok(()) };

        // Deterministic 64-char lowercase hex BLAKE3 content address.
        let id1 = signed.id();
        let id2 = signed.id();
        prop_assert_eq!(&id1, &id2);
        prop_assert_eq!(id1.len(), 64);
        prop_assert!(id1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let verified = signed.verify();
        prop_assert!(verified.is_ok());
        if let Ok(appeal) = verified {
            prop_assert_eq!(appeal.action_hash, action_hash);
            prop_assert_eq!(appeal.detail, detail);
            prop_assert_eq!(appeal.filed_at_ms, filed_at_ms);
        }

        // Tampering with signature hex must return AppealError::Signature.
        let mut bad_sig = signed.clone();
        let flipped = if bad_sig.signature.starts_with('0') { '1' } else { '0' };
        bad_sig.signature.replace_range(0..1, &flipped.to_string());
        prop_assert_eq!(bad_sig.verify(), Err(AppealError::Signature));

        // Appending trailing whitespace to signed JSON must fail signature verification.
        let mut tampered_body = signed.clone();
        tampered_body.appeal.push(' ');
        prop_assert_eq!(tampered_body.verify(), Err(AppealError::Signature));

        // Serde round-trip and deny_unknown_fields on SignedAppeal and Appeal.
        let json_str = serde_json::to_string(&signed);
        prop_assert!(json_str.is_ok());
        if let Ok(s) = json_str {
            let back: Result<SignedAppeal, _> = serde_json::from_str(&s);
            prop_assert_eq!(back.ok(), Some(signed.clone()));
        }
        let mut extra = serde_json::to_value(&signed).unwrap_or_default();
        if let Some(obj) = extra.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<SignedAppeal>(extra).is_err());

        let mut appeal_val: serde_json::Value =
            serde_json::from_str(&signed.appeal).unwrap_or_default();
        if let Some(obj) = appeal_val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<Appeal>(appeal_val).is_err());
    }

    #[test]
    fn signed_appeal_rejects_bad_action_hash_oversized_detail_and_control_chars(
        key_bytes in any::<[u8; 32]>(),
        action_hash in hex64_strategy(),
        bad_len in 0_usize..64,
        extra_bytes in 1_usize..=64,
        ctrl_code in prop_oneof![0_u8..9_u8, 11_u8..32_u8, Just(127_u8)],
        filed_at_ms in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);

        let short_hash: String = std::iter::repeat_n('a', bad_len).collect();
        prop_assert!(matches!(
            SignedAppeal::sign(&short_hash, "ok", filed_at_ms, &signing_key),
            Err(AppealError::Malformed(_))
        ));

        let too_long: String = std::iter::repeat_n('x', MAX_APPEAL_DETAIL_BYTES + extra_bytes).collect();
        prop_assert!(matches!(
            SignedAppeal::sign(&action_hash, &too_long, filed_at_ms, &signing_key),
            Err(AppealError::Malformed(_))
        ));

        let mut with_ctrl = String::from("reason ");
        with_ctrl.push(char::from(ctrl_code));
        prop_assert!(matches!(
            SignedAppeal::sign(&action_hash, &with_ctrl, filed_at_ms, &signing_key),
            Err(AppealError::Malformed(_))
        ));

        let log = AppealLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);
        prop_assert!(log.facts().is_empty());
        prop_assert!(log.get(&action_hash).is_none());
        prop_assert!(!APPEAL_DOMAIN.is_empty());
        prop_assert!(!APPEALS_FILE.is_empty());
        prop_assert!(MAX_APPEAL_BYTES > MAX_APPEAL_DETAIL_BYTES);
    }
}
