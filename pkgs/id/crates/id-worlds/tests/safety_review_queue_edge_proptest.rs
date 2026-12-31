//! Property-based edge-case tests for [`id_worlds::safety_review_queue`].
//!
//! Exercises signed closure validation boundaries (note length, control-char
//! filtering, malformed report IDs, oversize payloads, signature tampering),
//! moderator authorization and single-close invariants, JSONL disk persistence
//! and corruption rejection, and deterministic policy-ordered queue rebuilds.

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{HostedScope, ReportLog, ReportReason, ReportTarget, SignedReport};
use id_worlds::safety_review_queue::{
    CLOSURES_FILE, ClosureDecision, ClosureLog, MAX_CLOSURE_BYTES, MAX_CLOSURE_NOTE_BYTES,
    Moderators, QueueError, QueuePolicy, ReviewQueue, SignedClosure,
};
use id_worlds::world::Records;
use proptest::prelude::*;

const BASE_NOW_MS: u64 = 1_795_000_000_000;

fn key_from_byte(byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[byte; 32])
}

fn hex_from_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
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
        Just(ReportReason::Spam),
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Other),
    ]
}

fn arb_hex32() -> impl Strategy<Value = String> {
    proptest::array::uniform32(any::<u8>()).prop_map(|bytes| hex_from_bytes(&bytes))
}

fn arb_disallowed_control() -> impl Strategy<Value = char> {
    prop_oneof![
        (0x00_u8..=0x08_u8).prop_map(char::from),
        Just('\u{000b}'),
        Just('\u{000c}'),
        (0x0e_u8..=0x1f_u8).prop_map(char::from),
        Just('\u{007f}'),
    ]
}

fn hosted_scope() -> Result<HostedScope, String> {
    let mut scope = HostedScope::new();
    scope
        .host("quiz-hall", &Records::new())
        .map_err(|err| format!("host quiz-hall failed: {err}"))?;
    scope
        .host("chat-den", &Records::new())
        .map_err(|err| format!("host chat-den failed: {err}"))?;
    Ok(scope)
}

proptest! {
    #[test]
    fn signed_closure_note_boundaries_and_control_filtering(
        key_bytes in proptest::array::uniform32(any::<u8>()),
        report_id in arb_hex32(),
        decision in arb_decision(),
        safe_note in "[a-zA-Z0-9 .,:;!?\n\t_-]{0,160}",
        bad_ctrl in arb_disallowed_control(),
        decided_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);

        let signed = SignedClosure::sign(&report_id, decision, &safe_note, decided_at_ms, &key);
        prop_assert!(signed.is_ok());
        if let Ok(closure) = signed {
            let verified = closure.verify();
            prop_assert!(verified.is_ok());
            if let Ok(inner) = verified {
                prop_assert_eq!(inner.report_id, report_id.clone());
                prop_assert_eq!(inner.decision, decision);
                prop_assert_eq!(inner.note, safe_note.clone());
                prop_assert_eq!(inner.decided_at_ms, decided_at_ms);
            }
        }

        // Exact boundary length (MAX_CLOSURE_NOTE_BYTES) is accepted; +1 is rejected.
        let exact_max = "a".repeat(MAX_CLOSURE_NOTE_BYTES);
        prop_assert!(
            SignedClosure::sign(&report_id, decision, &exact_max, decided_at_ms, &key).is_ok()
        );
        let over_max = "a".repeat(MAX_CLOSURE_NOTE_BYTES + 1);
        prop_assert!(matches!(
            SignedClosure::sign(&report_id, decision, &over_max, decided_at_ms, &key),
            Err(QueueError::Malformed(_))
        ));

        // Disallowed control characters are rejected.
        let mut with_ctrl = safe_note;
        with_ctrl.push(bad_ctrl);
        prop_assert!(matches!(
            SignedClosure::sign(&report_id, decision, &with_ctrl, decided_at_ms, &key),
            Err(QueueError::Malformed(_))
        ));
    }

    #[test]
    fn signed_closure_malformed_id_and_tamper_rejection(
        key_bytes in proptest::array::uniform32(any::<u8>()),
        report_id in arb_hex32(),
        decision in arb_decision(),
        bad_id in "[A-Za-z0-9_-]{0,63}",
        decided_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);

        // Short / non-64-hex IDs fail sign.
        prop_assert!(matches!(
            SignedClosure::sign(&bad_id, decision, "", decided_at_ms, &key),
            Err(QueueError::Malformed(_))
        ));

        // Uppercase 64-hex ID fails sign.
        let upper = report_id.to_ascii_uppercase();
        if upper != report_id {
            prop_assert!(matches!(
                SignedClosure::sign(&upper, decision, "", decided_at_ms, &key),
                Err(QueueError::Malformed(_))
            ));
        }

        // Tampered signature fails verify with QueueError::Signature.
        if let Ok(mut signed) = SignedClosure::sign(&report_id, decision, "ok", decided_at_ms, &key) {
            let flipped = if signed.signature.starts_with('0') { '1' } else { '0' };
            signed.signature.replace_range(0..1, &flipped.to_string());
            prop_assert_eq!(signed.verify(), Err(QueueError::Signature));
        }

        // Oversized closure payload fails verify with QueueError::Malformed.
        let oversized = SignedClosure {
            closure: " ".repeat(MAX_CLOSURE_BYTES + 1),
            signature: "00".repeat(64),
        };
        prop_assert!(matches!(oversized.verify(), Err(QueueError::Malformed(_))));
    }

    #[test]
    fn closure_log_authorization_unknown_and_double_close(
        mod_byte in 1_u8..=120,
        stranger_byte in 121_u8..=250,
        reporter_byte in 1_u8..=250,
        reason in arb_reason(),
        decision in arb_decision(),
        unknown_id in arb_hex32(),
    ) {
        let scope = match hosted_scope() {
            Ok(s) => s,
            Err(msg) => return Err(TestCaseError::fail(msg)),
        };
        let mod_key = key_from_byte(mod_byte);
        let stranger_key = key_from_byte(stranger_byte);
        let moderators = Moderators::new([mod_key.verifying_key()]);

        let mut reports = ReportLog::new();
        let signed_report = match SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: "quiz-hall".to_owned(),
            },
            reason,
            "",
            BASE_NOW_MS - 10,
            &key_from_byte(reporter_byte),
        ) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("sign report: {err}"))),
        };
        let fact = match reports.file(signed_report, &scope, BASE_NOW_MS, None) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("file report: {err}"))),
        };

        let mut closures = ClosureLog::new();

        // Non-moderator cannot close.
        let stranger_closure = match SignedClosure::sign(
            &fact.id,
            decision,
            "",
            BASE_NOW_MS,
            &stranger_key,
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign stranger: {err}"))),
        };
        prop_assert!(matches!(
            closures.close(stranger_closure, &moderators, &reports, BASE_NOW_MS, None),
            Err(QueueError::NotModerator(_))
        ));
        prop_assert!(closures.is_empty());

        // Unknown report cannot close.
        if unknown_id != fact.id {
            let unknown_closure = match SignedClosure::sign(
                &unknown_id,
                decision,
                "",
                BASE_NOW_MS,
                &mod_key,
            ) {
                Ok(c) => c,
                Err(err) => return Err(TestCaseError::fail(format!("sign unknown: {err}"))),
            };
            prop_assert!(matches!(
                closures.close(unknown_closure, &moderators, &reports, BASE_NOW_MS, None),
                Err(QueueError::UnknownReport(_))
            ));
            prop_assert!(closures.is_empty());
        }

        // First authorized close succeeds.
        let first = match SignedClosure::sign(&fact.id, decision, "reviewed", BASE_NOW_MS, &mod_key) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign first: {err}"))),
        };
        let logged = match closures.close(first, &moderators, &reports, BASE_NOW_MS + 1, None) {
            Ok(l) => l,
            Err(err) => return Err(TestCaseError::fail(format!("close first: {err}"))),
        };
        prop_assert_eq!(logged.sequence, 1);
        prop_assert_eq!(closures.len(), 1);
        prop_assert!(closures.closure_of(&fact.id).is_some());

        // Second close on the same report is rejected.
        let second = match SignedClosure::sign(
            &fact.id,
            ClosureDecision::NoAction,
            "",
            BASE_NOW_MS + 2,
            &mod_key,
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("sign second: {err}"))),
        };
        prop_assert!(matches!(
            closures.close(second, &moderators, &reports, BASE_NOW_MS + 3, None),
            Err(QueueError::AlreadyClosed(_))
        ));
        prop_assert_eq!(closures.len(), 1);
    }

    #[test]
    fn review_queue_policy_ordering_and_disk_roundtrip(
        entries in proptest::collection::vec(
            (arb_reason(), 1_u64..=1000, any::<bool>(), arb_decision()),
            2..=7,
        ),
        policy_reasons in proptest::collection::vec(arb_reason(), 0..=4),
    ) {
        let dir = match tempfile::tempdir() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir: {err}"))),
        };
        let scope = match hosted_scope() {
            Ok(s) => s,
            Err(msg) => return Err(TestCaseError::fail(msg)),
        };
        let mod_key = key_from_byte(42);
        let moderators = Moderators::new([mod_key.verifying_key()]);

        let mut reports = ReportLog::new();
        let mut closures = ClosureLog::new();
        let mut expected_closed = 0_usize;

        for (idx, (reason, age_offset, should_close, decision)) in entries.into_iter().enumerate() {
            let reporter_byte = u8::try_from((idx % 200) + 1).unwrap_or(1);
            let filed_at = BASE_NOW_MS.saturating_sub(age_offset);
            let signed_report = match SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: if idx % 2 == 0 {
                        "quiz-hall".to_owned()
                    } else {
                        "chat-den".to_owned()
                    },
                },
                reason,
                "",
                filed_at,
                &key_from_byte(reporter_byte),
            ) {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("sign report: {err}"))),
            };
            let fact = match reports.file(signed_report, &scope, BASE_NOW_MS, Some(dir.path())) {
                Ok(f) => f,
                Err(err) => return Err(TestCaseError::fail(format!("file report: {err}"))),
            };
            if should_close {
                let signed_closure = match SignedClosure::sign(
                    &fact.id,
                    decision,
                    "",
                    BASE_NOW_MS + u64::try_from(idx).unwrap_or(0),
                    &mod_key,
                ) {
                    Ok(c) => c,
                    Err(err) => return Err(TestCaseError::fail(format!("sign closure: {err}"))),
                };
                if let Err(err) = closures.close(
                    signed_closure,
                    &moderators,
                    &reports,
                    BASE_NOW_MS + u64::try_from(idx).unwrap_or(0),
                    Some(dir.path()),
                ) {
                    return Err(TestCaseError::fail(format!("close report: {err}")));
                }
                expected_closed += 1;
            }
        }

        let policy = QueuePolicy {
            reason_order: policy_reasons.clone(),
        };
        let live = match ReviewQueue::rebuild(&reports, &closures, &policy) {
            Ok(q) => q,
            Err(err) => return Err(TestCaseError::fail(format!("rebuild live: {err}"))),
        };

        // Partition invariants.
        prop_assert_eq!(live.open().len() + live.closed().len(), reports.facts().len());
        prop_assert_eq!(live.closed().len(), expected_closed);
        for item in live.open() {
            prop_assert!(item.closure.is_none());
        }
        for item in live.closed() {
            prop_assert!(item.closure.is_some());
        }

        // Open ordering invariant: (policy rank, filed_at_ms, fact.sequence).
        let rank_of = |r: ReportReason| -> usize {
            policy_reasons
                .iter()
                .position(|&candidate| candidate == r)
                .unwrap_or(policy_reasons.len())
        };
        for pair in live.open().windows(2) {
            let lhs = (
                rank_of(pair[0].report.reason),
                pair[0].report.filed_at_ms,
                pair[0].fact.sequence,
            );
            let rhs = (
                rank_of(pair[1].report.reason),
                pair[1].report.filed_at_ms,
                pair[1].fact.sequence,
            );
            prop_assert!(lhs <= rhs);
        }

        // Disk reload round-trip matches live queue.
        let reloaded_reports = match ReportLog::load(dir.path()) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("load reports: {err}"))),
        };
        let reloaded_closures = match ClosureLog::load(dir.path()) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("load closures: {err}"))),
        };
        prop_assert_eq!(reloaded_closures.facts(), closures.facts());
        let rebuilt = match ReviewQueue::rebuild(&reloaded_reports, &reloaded_closures, &policy) {
            Ok(q) => q,
            Err(err) => return Err(TestCaseError::fail(format!("rebuild reloaded: {err}"))),
        };
        prop_assert_eq!(rebuilt, live);

        // Appending a malformed JSON line to closures.jsonl causes load failure.
        if expected_closed > 0 {
            let path = dir.path().join(CLOSURES_FILE);
            if let Ok(mut text) = std::fs::read_to_string(&path) {
                text.push_str("{\"sequence\":999}\n");
                if std::fs::write(&path, text).is_ok() {
                    prop_assert!(ClosureLog::load(dir.path()).is_err());
                }
            }
        }
    }
}
