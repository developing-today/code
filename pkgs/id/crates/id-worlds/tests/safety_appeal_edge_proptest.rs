//! Edge-case property-based tests for `id_worlds::safety_appeal`.
//!
//! Exercises Ed25519 sign/verify roundtrips, detail bounds and control-char
//! filtering, malformed action-hash and tampered-signature rejection,
//! duplicate-key / oversized JSON refusal, `AppealFact` id integrity, and
//! `AppealLog::file` clock-skew and unknown-action non-mutation guarantees.

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    AppealError, AppealFact, AppealLog, AppealStanding, MAX_APPEAL_BYTES, MAX_APPEAL_DETAIL_BYTES,
    QueueDecided, SignedAppeal,
};
use id_worlds::safety_report::MAX_FUTURE_SKEW_MS;
use id_worlds::safety_transparency::{
    TRANSPARENCY_SCHEMA_VERSION, TransparencyEntry, TransparencyView, ViewSection,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

struct AllowAllStanding;
impl AppealStanding for AllowAllStanding {
    fn may_appeal(&self, _appellant: &str, _entry: &TransparencyEntry) -> bool {
        true
    }
}

struct NoneDecided;
impl QueueDecided for NoneDecided {
    fn decided(&self, _id: &str) -> bool {
        false
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_signed_appeal_sign_verify_and_id_determinism(
        key_seed in any::<[u8; 32]>(),
        action_bytes in any::<[u8; 32]>(),
        detail in "[a-zA-Z0-9 .,;:!?/_\n\t-]{0,200}",
        filed_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let action_hash = encode_hex(&action_bytes);
        let Ok(signed) = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &key) else {
            prop_assert!(false, "valid appeal signing should succeed");
            unreachable!();
        };

        let id_a = signed.id();
        let id_b = signed.id();
        prop_assert_eq!(&id_a, &id_b);
        prop_assert_eq!(id_a.len(), 64);
        prop_assert!(id_a.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let Ok(verified) = signed.verify() else {
            prop_assert!(false, "signed appeal should verify");
            unreachable!();
        };
        prop_assert_eq!(verified.action_hash, action_hash);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);
        prop_assert_eq!(verified.appellant, encode_hex(&key.verifying_key().to_bytes()));
    }

    #[test]
    fn prop_signed_appeal_rejects_oversized_or_control_char_detail(
        key_seed in any::<[u8; 32]>(),
        action_bytes in any::<[u8; 32]>(),
        extra in 1usize..=64usize,
        ctrl_code in prop_oneof![Just('\x00'), Just('\x07'), Just('\r'), Just('\x1b'), Just('\x7f')],
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let action_hash = encode_hex(&action_bytes);

        let too_long = "x".repeat(MAX_APPEAL_DETAIL_BYTES.saturating_add(extra));
        prop_assert!(matches!(
            SignedAppeal::sign(&action_hash, &too_long, 1_000, &key),
            Err(AppealError::Malformed(_))
        ));

        let bad_ctrl = format!("reason{ctrl_code}here");
        prop_assert!(matches!(
            SignedAppeal::sign(&action_hash, &bad_ctrl, 1_000, &key),
            Err(AppealError::Malformed(_))
        ));
    }

    #[test]
    fn prop_signed_appeal_rejects_bad_hash_and_tampered_signature(
        key_seed in any::<[u8; 32]>(),
        action_bytes in any::<[u8; 32]>(),
        bad_hash in "[A-F0-9]{1,63}",
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        prop_assert!(matches!(
            SignedAppeal::sign(&bad_hash, "valid", 1_000, &key),
            Err(AppealError::Malformed(_))
        ));

        let action_hash = encode_hex(&action_bytes);
        let Ok(mut signed) = SignedAppeal::sign(&action_hash, "valid detail", 1_000, &key) else {
            prop_assert!(false, "sign failed");
            unreachable!();
        };
        let flipped_first = if signed.signature.starts_with('0') { '1' } else { '0' };
        let tail = signed.signature.get(1..).unwrap_or("");
        signed.signature = format!("{flipped_first}{tail}");
        prop_assert_eq!(signed.verify(), Err(AppealError::Signature));
    }

    #[test]
    fn prop_signed_appeal_rejects_duplicate_keys_and_oversized_document(
        action_bytes in any::<[u8; 32]>(),
        extra in 1usize..=64usize,
    ) {
        let action_hash = encode_hex(&action_bytes);
        let dup_json = format!(
            r#"{{"appellant":"{}","action_hash":"{action_hash}","detail":"a","detail":"b","filed_at_ms":1}}"#,
            "00".repeat(32)
        );
        let dup_signed = SignedAppeal {
            appeal: dup_json,
            signature: "00".repeat(64),
        };
        prop_assert!(matches!(dup_signed.verify(), Err(AppealError::Malformed(_))));

        let huge_signed = SignedAppeal {
            appeal: " ".repeat(MAX_APPEAL_BYTES.saturating_add(extra)),
            signature: "00".repeat(64),
        };
        prop_assert!(matches!(huge_signed.verify(), Err(AppealError::Malformed(_))));
    }

    #[test]
    fn prop_appeal_fact_rejects_mismatched_id(
        key_seed in any::<[u8; 32]>(),
        action_bytes in any::<[u8; 32]>(),
        seq in 1u64..=1_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let action_hash = encode_hex(&action_bytes);
        let Ok(signed) = SignedAppeal::sign(&action_hash, "check id", 5_000, &key) else {
            prop_assert!(false, "sign failed");
            unreachable!();
        };
        let real_id = signed.id();
        let bad_first = if real_id.starts_with('a') { 'b' } else { 'a' };
        let bad_id = format!("{bad_first}{}", real_id.get(1..).unwrap_or(""));
        let fact = AppealFact {
            sequence: seq,
            id: bad_id,
            received_at_ms: 5_000,
            signed,
        };
        prop_assert!(matches!(fact.appeal(), Err(AppealError::Malformed(_))));
    }

    #[test]
    fn prop_appeal_log_rejects_future_skew_and_unknown_action_without_mutating(
        key_seed in any::<[u8; 32]>(),
        action_bytes in any::<[u8; 32]>(),
        now_ms in 0u64..=1_000_000_000_000u64,
        skew_extra in 1u64..=1_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let action_hash = encode_hex(&action_bytes);
        // TransparencyView has no Default (safety_transparency.rs:212
        // derives Clone/Debug/PartialEq/Eq/Serialize only); its fields
        // are pub (safety_transparency.rs:213) and ViewSection is
        // Default (safety_transparency.rs:185), so an empty view is
        // built directly, as in safety_appeal_b80.rs.
        let view = TransparencyView {
            schema_version: TRANSPARENCY_SCHEMA_VERSION,
            world_id: String::new(),
            world_actions: ViewSection::default(),
            report_closures: ViewSection::default(),
            appeal_decisions: ViewSection::default(),
            journal_torn_tail: false,
        };
        let mut log = AppealLog::new();

        let future_ts = now_ms
            .saturating_add(MAX_FUTURE_SKEW_MS)
            .saturating_add(skew_extra);
        let Ok(future_appeal) = SignedAppeal::sign(&action_hash, "too early", future_ts, &key) else {
            prop_assert!(false, "sign failed");
            unreachable!();
        };
        let res = log.file(future_appeal, &view, &AllowAllStanding, &NoneDecided, now_ms, None);
        // Hoisted: struct-pattern braces break prop_assert!'s
        // format-string stringification.
        let from_future = matches!(res, Err(AppealError::FromTheFuture { .. }));
        prop_assert!(from_future);
        prop_assert!(log.is_empty());

        let Ok(valid_time_appeal) = SignedAppeal::sign(&action_hash, "missing action", now_ms, &key)
        else {
            prop_assert!(false, "sign failed");
            unreachable!();
        };
        let res2 = log.file(
            valid_time_appeal,
            &view,
            &AllowAllStanding,
            &NoneDecided,
            now_ms,
            None,
        );
        prop_assert_eq!(res2, Err(AppealError::UnknownAction(action_hash)));
        prop_assert_eq!(log.len(), 0);
    }
}
