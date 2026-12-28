//! Property-based audit tests for `id_worlds::safety_review_queue`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/safety_review_queue.rs`.
//! Run: `gemini-id-worlds-audit-20261227-195047` (Refs #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, MAX_CLOSURE_NOTE_BYTES, Moderators, QueueError, QueueItems,
    QueuePolicy, SignedClosure,
};
use proptest::prelude::*;

struct ReportSet(BTreeSet<String>);

impl QueueItems for ReportSet {
    fn holds(&self, id: &str) -> bool {
        self.0.contains(id)
    }
}

fn decision_strategy() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

fn report_id_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{16,64}"
}

fn note_strategy() -> impl Strategy<Value = String> {
    "[A-Za-z0-9 .,_-]{0,80}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_signed_closure_roundtrips_and_rejects_tampering_or_oversized_note(
        key_seed in prop::array::uniform32(any::<u8>()),
        report_id in report_id_strategy(),
        decision in decision_strategy(),
        note in note_strategy(),
        decided_at_ms in 1_000u64..1_000_000u64,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let signed = match SignedClosure::sign(&report_id, decision, &note, decided_at_ms, &signing_key) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };
        let verified = match signed.verify() {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("verify failed: {err}"))),
        };
        prop_assert_eq!(&verified.report_id, &report_id);
        prop_assert_eq!(verified.decision, decision);
        prop_assert_eq!(&verified.note, &note);
        prop_assert_eq!(verified.decided_at_ms, decided_at_ms);

        // Tampering with signature fails verification.
        let mut bad_sig = signed.clone();
        bad_sig.signature = "00".repeat(64);
        prop_assert!(bad_sig.verify().is_err());

        // Tampering with signed JSON body fails verification.
        let mut bad_body = signed;
        bad_body.closure.push(' ');
        prop_assert!(bad_body.verify().is_err());

        // Oversized note is refused at sign time.
        let long_note = "n".repeat(MAX_CLOSURE_NOTE_BYTES.saturating_add(1));
        let err = SignedClosure::sign(&report_id, decision, &long_note, decided_at_ms, &signing_key);
        prop_assert!(matches!(err, Err(QueueError::Malformed(_))));
    }

    #[test]
    fn prop_closure_log_enforces_moderator_known_report_and_single_close(
        mod_seed in prop::array::uniform32(any::<u8>()),
        outsider_seed in prop::array::uniform32(any::<u8>()),
        known_report in report_id_strategy(),
        unknown_report in report_id_strategy(),
        decision in decision_strategy(),
        now_ms in 1_000u64..1_000_000u64,
    ) {
        prop_assume!(mod_seed != outsider_seed);
        prop_assume!(known_report != unknown_report);

        let mod_key = SigningKey::from_bytes(&mod_seed);
        let outsider_key = SigningKey::from_bytes(&outsider_seed);
        let moderators = Moderators::new([mod_key.verifying_key()]);

        let mut known_set = BTreeSet::new();
        known_set.insert(known_report.clone());
        let items = ReportSet(known_set);

        let mut log = ClosureLog::new();
        prop_assert!(log.is_empty());

        // Non-moderator closure is refused without mutating the log.
        let outsider_signed = match SignedClosure::sign(&known_report, decision, "", now_ms, &outsider_key) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("outsider sign failed: {err}"))),
        };
        let non_mod_err = log.close(outsider_signed, &moderators, &items, now_ms, None);
        prop_assert!(matches!(non_mod_err, Err(QueueError::NotModerator(_))));
        prop_assert!(log.is_empty());

        // Unknown report is refused without mutating the log.
        let unknown_signed = match SignedClosure::sign(&unknown_report, decision, "", now_ms, &mod_key) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("unknown sign failed: {err}"))),
        };
        let unknown_err = log.close(unknown_signed, &moderators, &items, now_ms, None);
        prop_assert!(matches!(unknown_err, Err(QueueError::UnknownReport(_))));
        prop_assert!(log.is_empty());

        // Authorized closure on known report succeeds with sequence 1.
        let valid_signed = match SignedClosure::sign(&known_report, decision, "reviewed", now_ms, &mod_key) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("valid sign failed: {err}"))),
        };
        let fact = match log.close(valid_signed.clone(), &moderators, &items, now_ms, None) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("close failed: {err}"))),
        };
        prop_assert_eq!(fact.sequence, 1);
        prop_assert_eq!(fact.logged_at_ms, now_ms);
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.closure_of(&known_report), Some(&fact));

        // Closing the same report again is refused with AlreadyClosed.
        let dup_err = log.close(valid_signed, &moderators, &items, now_ms.saturating_add(1), None);
        prop_assert!(matches!(dup_err, Err(QueueError::AlreadyClosed(_))));
        prop_assert_eq!(log.len(), 1);
    }

    #[test]
    fn prop_queue_policy_json_roundtrip_and_unknown_field_rejection(
        rotate in 0usize..4usize,
    ) {
        let mut policy = QueuePolicy::default();
        policy.reason_order.rotate_left(rotate);
        let encoded = match serde_json::to_string(&policy) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("serialize policy failed: {err}"))),
        };
        let decoded: QueuePolicy = match serde_json::from_str(&encoded) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize policy failed: {err}"))),
        };
        prop_assert_eq!(decoded, policy);

        let extra = r#"{"reason_order":["abuse"],"unexpected":true}"#;
        prop_assert!(serde_json::from_str::<QueuePolicy>(extra).is_err());
    }
}
