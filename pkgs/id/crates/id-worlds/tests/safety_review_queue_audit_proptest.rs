//! Property-based audit tests for `id_worlds::safety_review_queue`.
//!
//! Verifies Ed25519 `SignedClosure::sign` / `verify` round-trips, tamper
//! detection, report-id and note validation bounds, `ClosureLog::close`
//! authority/membership/duplicate/sequence invariants, and strict JSON
//! serde contracts (`deny_unknown_fields`, `skip_serializing_if`).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::ReportReason;
use id_worlds::safety_review_queue::{
    Closure, ClosureDecision, ClosureLog, MAX_CLOSURE_BYTES, MAX_CLOSURE_NOTE_BYTES, Moderators,
    QueueError, QueueItems, QueuePolicy, SignedClosure,
};
use proptest::prelude::*;

struct StaticItems(BTreeSet<String>);

impl QueueItems for StaticItems {
    fn holds(&self, id: &str) -> bool {
        self.0.contains(id)
    }
}

fn encode_hex_32(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn arb_decision() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

fn arb_reason() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Spam),
        Just(ReportReason::Other),
    ]
}

fn arb_clean_note() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,;:!?_\\-\n\t]{0,80}"
}

proptest! {
    #[test]
    fn signed_closure_sign_and_verify_roundtrip_and_tamper_detection(
        key_bytes in prop::array::uniform32(any::<u8>()),
        report_bytes in prop::array::uniform32(any::<u8>()),
        decision in arb_decision(),
        note in arb_clean_note(),
        decided_at_ms in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let report_id = encode_hex_32(report_bytes);
        let expected_mod = encode_hex_32(signing_key.verifying_key().to_bytes());

        let Ok(signed) = SignedClosure::sign(&report_id, decision, &note, decided_at_ms, &signing_key) else {
            return Err(TestCaseError::fail("valid SignedClosure::sign failed"));
        };
        let Ok(verified) = signed.verify() else {
            return Err(TestCaseError::fail("freshly signed closure failed verify"));
        };

        prop_assert_eq!(&verified.moderator, &expected_mod);
        prop_assert_eq!(&verified.report_id, &report_id);
        prop_assert_eq!(verified.decision, decision);
        prop_assert_eq!(&verified.note, &note);
        prop_assert_eq!(verified.decided_at_ms, decided_at_ms);

        // Flipping first hex nibble of signature must fail with QueueError::Signature
        let mut tampered_sig = signed.clone();
        let first_char = if tampered_sig.signature.starts_with('0') { '1' } else { '0' };
        tampered_sig.signature.replace_range(0..1, &first_char.to_string());
        prop_assert_eq!(tampered_sig.verify(), Err(QueueError::Signature));

        // Modifying signed closure JSON while keeping old signature must fail verify
        let mut tampered_body = signed;
        tampered_body.closure.push(' ');
        prop_assert_eq!(tampered_body.verify(), Err(QueueError::Signature));
    }

    #[test]
    fn signed_closure_rejects_bad_report_id_control_chars_and_bounds(
        key_bytes in prop::array::uniform32(any::<u8>()),
        report_bytes in prop::array::uniform32(any::<u8>()),
        decision in arb_decision(),
        bad_ctrl in prop::sample::select(vec!['\x00', '\x07', '\x08', '\x0c', '\r', '\x1b', '\x7f']),
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let valid_report_id = encode_hex_32(report_bytes);

        // Too short report id
        let short_id = &valid_report_id[..62];
        prop_assert!(matches!(
            SignedClosure::sign(short_id, decision, "", 1, &signing_key),
            Err(QueueError::Malformed(_))
        ));

        // Disallowed control character in note
        let bad_note = format!("ok{bad_ctrl}bad");
        prop_assert!(matches!(
            SignedClosure::sign(&valid_report_id, decision, &bad_note, 1, &signing_key),
            Err(QueueError::Malformed(_))
        ));

        // Oversized note (> MAX_CLOSURE_NOTE_BYTES)
        let huge_note = "a".repeat(MAX_CLOSURE_NOTE_BYTES.saturating_add(1));
        prop_assert!(matches!(
            SignedClosure::sign(&valid_report_id, decision, &huge_note, 1, &signing_key),
            Err(QueueError::Malformed(_))
        ));

        // Oversized signed closure JSON (> MAX_CLOSURE_BYTES) rejected by verify()
        let oversized = SignedClosure {
            closure: "x".repeat(MAX_CLOSURE_BYTES.saturating_add(1)),
            signature: "00".repeat(64),
        };
        prop_assert!(matches!(oversized.verify(), Err(QueueError::Malformed(_))));
    }

    #[test]
    fn closure_log_close_enforces_authority_membership_uniqueness_and_sequence(
        mod_bytes in prop::array::uniform32(any::<u8>()),
        outsider_bytes in prop::array::uniform32(any::<u8>()),
        report_ids_raw in prop::collection::btree_set(prop::array::uniform32(any::<u8>()), 1..6),
        unknown_raw in prop::array::uniform32(any::<u8>()),
        decision in arb_decision(),
    ) {
        let mod_key = SigningKey::from_bytes(&mod_bytes);
        let outsider_key = SigningKey::from_bytes(&outsider_bytes);
        let authority = Moderators::new([mod_key.verifying_key()]);

        let known_ids: Vec<String> = report_ids_raw.iter().copied().map(encode_hex_32).collect();
        let items = StaticItems(known_ids.iter().cloned().collect());
        let mut log = ClosureLog::new();
        prop_assert!(log.is_empty());

        // Non-moderator rejected when keys differ
        if outsider_key.verifying_key() != mod_key.verifying_key() {
            let Ok(outsider_signed) =
                SignedClosure::sign(&known_ids[0], decision, "", 100, &outsider_key)
            else {
                return Err(TestCaseError::fail("outsider sign failed"));
            };
            prop_assert!(matches!(
                log.close(outsider_signed, &authority, &items, 100, None),
                Err(QueueError::NotModerator(_))
            ));
            prop_assert!(log.is_empty());
        }

        // Unknown report rejected
        let unknown_id = encode_hex_32(unknown_raw);
        if !items.holds(&unknown_id) {
            let Ok(unknown_signed) =
                SignedClosure::sign(&unknown_id, decision, "", 100, &mod_key)
            else {
                return Err(TestCaseError::fail("unknown report sign failed"));
            };
            prop_assert_eq!(
                log.close(unknown_signed, &authority, &items, 100, None),
                Err(QueueError::UnknownReport(unknown_id))
            );
            prop_assert!(log.is_empty());
        }

        // Valid closures assign sequential 1..=N and reject duplicates
        for (idx, rid) in known_ids.iter().enumerate() {
            let expected_seq = u64::try_from(idx).unwrap_or(u64::MAX).saturating_add(1);
            let Ok(signed) = SignedClosure::sign(rid, decision, "reviewed", 1_000, &mod_key) else {
                return Err(TestCaseError::fail("moderator sign failed"));
            };
            let Ok(fact) = log.close(signed.clone(), &authority, &items, 1_000, None) else {
                return Err(TestCaseError::fail("valid moderator close failed"));
            };
            prop_assert_eq!(fact.sequence, expected_seq);
            prop_assert_eq!(log.closure_of(rid), Some(&fact));

            let dup = log.close(signed, &authority, &items, 1_001, None);
            prop_assert_eq!(dup, Err(QueueError::AlreadyClosed(rid.clone())));
        }

        prop_assert_eq!(log.len(), known_ids.len());
        prop_assert_eq!(log.facts().len(), known_ids.len());
    }

    #[test]
    fn closure_and_queue_policy_serde_roundtrip_and_deny_unknown_fields(
        mod_bytes in prop::array::uniform32(any::<u8>()),
        report_bytes in prop::array::uniform32(any::<u8>()),
        decision in arb_decision(),
        note in arb_clean_note(),
        decided_at_ms in any::<u64>(),
        reason_order in prop::collection::vec(arb_reason(), 0..5),
    ) {
        let closure = Closure {
            moderator: encode_hex_32(mod_bytes),
            report_id: encode_hex_32(report_bytes),
            decision,
            note: note.clone(),
            decided_at_ms,
        };
        let Ok(c_json) = serde_json::to_string(&closure) else {
            return Err(TestCaseError::fail("Closure failed to serialize"));
        };
        if note.is_empty() {
            prop_assert!(!c_json.contains("\"note\""));
        }
        let Ok(c_back) = serde_json::from_str::<Closure>(&c_json) else {
            return Err(TestCaseError::fail("Closure failed to deserialize"));
        };
        prop_assert_eq!(c_back, closure);

        let policy = QueuePolicy { reason_order };
        let Ok(p_json) = serde_json::to_string(&policy) else {
            return Err(TestCaseError::fail("QueuePolicy failed to serialize"));
        };
        let Ok(p_back) = serde_json::from_str::<QueuePolicy>(&p_json) else {
            return Err(TestCaseError::fail("QueuePolicy failed to deserialize"));
        };
        prop_assert_eq!(p_back, policy);

        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&p_json) else {
            return Err(TestCaseError::fail("QueuePolicy JSON failed to parse as Value"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra_field".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<QueuePolicy>(val).is_err());
    }
}
