//! Property-based invariant tests for `safety_review_queue` (#20785).
//!
//! Exercises `SignedClosure::sign`/`verify` round-trips, note and report-id
//! bounds, signature tamper rejection, `Moderators` authority checks,
//! `QueueItems` tuple union, and `ClosureLog::close` monotonicity and
//! duplicate-closure refusal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, MAX_CLOSURE_NOTE_BYTES, ModeratorAuthority, Moderators,
    QueueError, QueueItems, SignedClosure,
};
use proptest::prelude::*;

struct SetItems(BTreeSet<String>);

impl QueueItems for SetItems {
    fn holds(&self, id: &str) -> bool {
        self.0.contains(id)
    }
}

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}".prop_map(String::from)
}

fn decision_strategy() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

fn safe_note_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,;:!?_\n\t-]{0,128}".prop_map(String::from)
}

proptest! {
    #[test]
    fn signed_closure_roundtrip_tamper_and_bounds(
        seed in any::<[u8; 32]>(),
        report_id in hex64_strategy(),
        decision in decision_strategy(),
        note in safe_note_strategy(),
        decided_at_ms in any::<u64>(),
        bad_ctrl in prop_oneof![Just('\u{0000}'), Just('\u{0007}'), Just('\u{001b}')],
    ) {
        let key = SigningKey::from_bytes(&seed);
        let signed = match SignedClosure::sign(&report_id, decision, &note, decided_at_ms, &key) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "valid SignedClosure::sign failed: {err:?}");
                return Ok(());
            }
        };

        let verified = match signed.verify() {
            Ok(c) => c,
            Err(err) => {
                prop_assert!(false, "valid SignedClosure::verify failed: {err:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(&verified.report_id, &report_id);
        prop_assert_eq!(verified.decision, decision);
        prop_assert_eq!(&verified.note, &note);
        prop_assert_eq!(verified.decided_at_ms, decided_at_ms);

        // Tampering the signature hex must fail verification.
        let mut tampered_sig = signed.clone();
        if let Some(first) = tampered_sig.signature.chars().next() {
            let replacement = if first == '0' { '1' } else { '0' };
            tampered_sig.signature.replace_range(0..1, &replacement.to_string());
        }
        prop_assert_eq!(tampered_sig.verify(), Err(QueueError::Signature));

        // Oversized note and forbidden control characters are refused.
        let too_long = "x".repeat(MAX_CLOSURE_NOTE_BYTES + 1);
        prop_assert!(matches!(
            SignedClosure::sign(&report_id, decision, &too_long, decided_at_ms, &key),
            Err(QueueError::Malformed(_))
        ));

        let ctrl_note = format!("bad{bad_ctrl}note");
        prop_assert!(matches!(
            SignedClosure::sign(&report_id, decision, &ctrl_note, decided_at_ms, &key),
            Err(QueueError::Malformed(_))
        ));

        // Non-64-hex report_id is refused.
        prop_assert!(matches!(
            SignedClosure::sign("not-hex", decision, "", decided_at_ms, &key),
            Err(QueueError::Malformed(_))
        ));
    }

    #[test]
    fn closure_log_authority_unknown_duplicate_and_sequence_monotonicity(
        mod_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        known_ids in prop::collection::btree_set(hex64_strategy(), 1..6),
        unknown_id in hex64_strategy(),
        now_ms in any::<u64>(),
    ) {
        let mod_key = SigningKey::from_bytes(&mod_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let authority = Moderators::new([mod_key.verifying_key()]);

        let known_vec: Vec<String> = known_ids.iter().cloned().collect();
        let mid = known_vec.len() / 2;
        let left = SetItems(known_vec[..mid].iter().cloned().collect());
        let right = SetItems(known_vec[mid..].iter().cloned().collect());
        let combined = (left, right);

        let mut log = ClosureLog::new();

        // Unknown report is rejected without mutating log.
        if !known_ids.contains(&unknown_id) {
            if let Ok(signed) = SignedClosure::sign(&unknown_id, ClosureDecision::NoAction, "", now_ms, &mod_key) {
                prop_assert_eq!(
                    log.close(signed, &authority, &combined, now_ms, None),
                    Err(QueueError::UnknownReport(unknown_id))
                );
                prop_assert!(log.facts().is_empty());
            }
        }

        // Non-moderator signer is rejected.
        if mod_key.verifying_key() != other_key.verifying_key() {
            let first_id = &known_vec[0];
            if let Ok(signed) = SignedClosure::sign(first_id, ClosureDecision::Actioned, "", now_ms, &other_key) {
                let verified = signed.verify();
                prop_assert!(verified.is_ok());
                if let Ok(closure) = &verified {
                    prop_assert!(!authority.is_moderator(&closure.moderator));
                }
                prop_assert!(matches!(
                    log.close(signed, &authority, &combined, now_ms, None),
                    Err(QueueError::NotModerator(_))
                ));
                prop_assert!(log.facts().is_empty());
            }
        }

        // Closing each known report yields strictly monotonic 1-based sequence numbers.
        for (idx, rid) in known_vec.iter().enumerate() {
            let signed = match SignedClosure::sign(rid, ClosureDecision::Actioned, "ok", now_ms, &mod_key) {
                Ok(s) => s,
                Err(err) => {
                    prop_assert!(false, "sign failed: {err:?}");
                    return Ok(());
                }
            };
            let fact = match log.close(signed.clone(), &authority, &combined, now_ms, None) {
                Ok(f) => f,
                Err(err) => {
                    prop_assert!(false, "close failed: {err:?}");
                    return Ok(());
                }
            };
            let expected_seq = u64::try_from(idx + 1).unwrap_or(u64::MAX);
            prop_assert_eq!(fact.sequence, expected_seq);
            prop_assert_eq!(fact.logged_at_ms, now_ms);
            prop_assert_eq!(log.closure_of(rid), Some(&fact));

            // Second close of the same report_id is refused with AlreadyClosed.
            prop_assert_eq!(
                log.close(signed, &authority, &combined, now_ms, None),
                Err(QueueError::AlreadyClosed(rid.clone()))
            );
        }
        prop_assert_eq!(log.facts().len(), known_vec.len());
    }
}
