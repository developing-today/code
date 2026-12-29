//! Property-based tests for `id_worlds::safety_review_queue` (Refs #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{HostedScope, ReportLog, ReportReason, ReportTarget, SignedReport};
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, MAX_CLOSURE_BYTES, MAX_CLOSURE_NOTE_BYTES, Moderators, QueueError,
    QueuePolicy, ReviewQueue, SignedClosure,
};
use id_worlds::world::Records;
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

const BASE_NOW_MS: u64 = 1_795_000_000_000;

fn decision_strategy() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

fn reason_strategy() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Spam),
        Just(ReportReason::Other),
    ]
}

fn valid_note_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,;:\n\t_-]{0,120}"
}

fn hosted_scope() -> Result<HostedScope, String> {
    let mut scope = HostedScope::new();
    scope
        .host("world-alpha", &Records::new())
        .map_err(|e| format!("{e}"))?;
    scope
        .host("world-beta", &Records::new())
        .map_err(|e| format!("{e}"))?;
    Ok(scope)
}

proptest! {
    #[test]
    fn prop_signed_closure_roundtrip_and_tamper_rejection(
        id_bytes in any::<[u8; 32]>(),
        decision in decision_strategy(),
        note in valid_note_strategy(),
        decided_at_ms in any::<u64>(),
        key_byte in 1u8..=250u8,
    ) {
        let report_id = encode_hex(&id_bytes);
        let moderator = SigningKey::from_bytes(&[key_byte; 32]);

        let signed = SignedClosure::sign(&report_id, decision, &note, decided_at_ms, &moderator)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(signed.closure.len() <= MAX_CLOSURE_BYTES);

        let verified = signed
            .verify()
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&verified.report_id, &report_id);
        prop_assert_eq!(verified.decision, decision);
        prop_assert_eq!(&verified.note, &note);
        prop_assert_eq!(verified.decided_at_ms, decided_at_ms);
        prop_assert_eq!(
            verified.moderator,
            encode_hex(&moderator.verifying_key().to_bytes())
        );

        // Wire JSON round-trip preserves SignedClosure identically.
        let wire = serde_json::to_string(&signed).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let decoded: SignedClosure =
            serde_json::from_str(&wire).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&decoded, &signed);

        // Tampering with the signature fails verification with QueueError::Signature.
        let mut tampered_sig = signed.clone();
        let replacement = if tampered_sig.signature.starts_with('0') { '1' } else { '0' };
        tampered_sig.signature.replace_range(0..1, &replacement.to_string());
        prop_assert_eq!(tampered_sig.verify(), Err(QueueError::Signature));
    }

    #[test]
    fn prop_signed_closure_rejects_bad_ids_and_control_chars(
        bad_id in "[a-z0-9]{0,63}",
        ctrl in prop_oneof![Just('\x00'), Just('\x07'), Just('\r'), Just('\x1b')],
        prefix in "[a-z]{0,16}",
        suffix in "[a-z]{0,16}",
        decision in decision_strategy(),
    ) {
        let moderator = SigningKey::from_bytes(&[9; 32]);
        let res_id = SignedClosure::sign(&bad_id, decision, "", BASE_NOW_MS, &moderator);
        prop_assert!(matches!(res_id, Err(QueueError::Malformed(_))));

        let valid_id = encode_hex(&[0xab; 32]);
        let bad_note = format!("{prefix}{ctrl}{suffix}");
        let res_ctrl = SignedClosure::sign(&valid_id, decision, &bad_note, BASE_NOW_MS, &moderator);
        prop_assert!(matches!(res_ctrl, Err(QueueError::Malformed(_))));

        let overlong = "a".repeat(MAX_CLOSURE_NOTE_BYTES + 1);
        let res_len = SignedClosure::sign(&valid_id, decision, &overlong, BASE_NOW_MS, &moderator);
        prop_assert!(matches!(res_len, Err(QueueError::Malformed(_))));
    }

    #[test]
    fn prop_review_queue_policy_ordering_and_closure_partition(
        items in prop::collection::vec(
            (reason_strategy(), 0u64..10_000u64, any::<bool>(), decision_strategy()),
            1..10,
        ),
        policy_order in prop::collection::vec(reason_strategy(), 0..4),
    ) {
        let scope = hosted_scope().map_err(TestCaseError::fail)?;
        let mod_key = SigningKey::from_bytes(&[40; 32]);
        let outsider_key = SigningKey::from_bytes(&[41; 32]);
        let authority = Moderators::new([mod_key.verifying_key()]);

        let mut report_log = ReportLog::new();
        let mut closure_log = ClosureLog::new();
        let mut closed_ids = BTreeSet::new();

        for (idx, (reason, offset_ms, should_close, decision)) in items.iter().enumerate() {
            let reporter = SigningKey::from_bytes(&[(idx as u8).saturating_add(1); 32]);
            let world = if idx % 2 == 0 { "world-alpha" } else { "world-beta" };
            let signed_report = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: world.to_owned(),
                },
                *reason,
                "",
                BASE_NOW_MS.saturating_sub(*offset_ms),
                &reporter,
            )
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

            let fact = report_log
                .file(signed_report, &scope, BASE_NOW_MS, None)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;

            if *should_close {
                // Non-moderator cannot close.
                let unauthorized = SignedClosure::sign(
                    &fact.id,
                    *decision,
                    "nope",
                    BASE_NOW_MS,
                    &outsider_key,
                )
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
                let unauth_res =
                    closure_log.close(unauthorized, &authority, &report_log, BASE_NOW_MS, None);
                prop_assert!(matches!(unauth_res, Err(QueueError::NotModerator(_))));

                // Authorized moderator closes cleanly.
                let signed_closure = SignedClosure::sign(
                    &fact.id,
                    *decision,
                    "reviewed",
                    BASE_NOW_MS,
                    &mod_key,
                )
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
                let closed_fact = closure_log
                    .close(signed_closure.clone(), &authority, &report_log, BASE_NOW_MS, None)
                    .map_err(|e| TestCaseError::fail(format!("{e}")))?;
                prop_assert_eq!(closed_fact.sequence, closure_log.len() as u64);
                closed_ids.insert(fact.id.clone());

                // Double-closing fails with AlreadyClosed.
                let dup_res =
                    closure_log.close(signed_closure, &authority, &report_log, BASE_NOW_MS, None);
                prop_assert!(matches!(dup_res, Err(QueueError::AlreadyClosed(_))));
            }
        }

        // Unknown report id fails with UnknownReport.
        let unknown_id = encode_hex(&[0xff; 32]);
        if report_log.get(&unknown_id).is_none() {
            let unknown_closure = SignedClosure::sign(
                &unknown_id,
                ClosureDecision::NoAction,
                "",
                BASE_NOW_MS,
                &mod_key,
            )
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            let unk_res =
                closure_log.close(unknown_closure, &authority, &report_log, BASE_NOW_MS, None);
            prop_assert!(matches!(unk_res, Err(QueueError::UnknownReport(_))));
        }

        let policy = QueuePolicy {
            reason_order: policy_order.clone(),
        };
        let queue = ReviewQueue::rebuild(&report_log, &closure_log, &policy)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let queue_again = ReviewQueue::rebuild(&report_log, &closure_log, &policy)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&queue, &queue_again);

        prop_assert_eq!(queue.open().len() + queue.closed().len(), report_log.facts().len());
        prop_assert_eq!(queue.closed().len(), closed_ids.len());

        // Verify open reports strictly follow (policy_rank, filed_at_ms, sequence).
        let rank_of = |r: ReportReason| {
            policy_order
                .iter()
                .position(|listed| *listed == r)
                .unwrap_or(policy_order.len())
        };
        for pair in queue.open().windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            let key_a = (rank_of(a.report.reason), a.report.filed_at_ms, a.fact.sequence);
            let key_b = (rank_of(b.report.reason), b.report.filed_at_ms, b.fact.sequence);
            prop_assert!(key_a <= key_b);
            prop_assert!(a.closure.is_none());
        }
        for item in queue.closed() {
            prop_assert!(item.closure.is_some());
            prop_assert!(closed_ids.contains(&item.fact.id));
        }
    }

    #[test]
    fn prop_closure_log_disk_persistence_roundtrip(
        decisions in prop::collection::vec((decision_strategy(), valid_note_strategy()), 1..6),
    ) {
        let scope = hosted_scope().map_err(TestCaseError::fail)?;
        let dir = tempfile::tempdir().map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let mod_key = SigningKey::from_bytes(&[55; 32]);
        let authority = Moderators::new([mod_key.verifying_key()]);

        let mut report_log = ReportLog::new();
        let mut closure_log = ClosureLog::new();

        for (idx, (decision, note)) in decisions.iter().enumerate() {
            let reporter = SigningKey::from_bytes(&[(idx as u8).saturating_add(10); 32]);
            let signed_report = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "world-alpha".to_owned(),
                },
                ReportReason::Spam,
                "",
                BASE_NOW_MS.saturating_add(idx as u64),
                &reporter,
            )
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            let fact = report_log
                .file(signed_report, &scope, BASE_NOW_MS, None)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;

            let signed_closure = SignedClosure::sign(
                &fact.id,
                *decision,
                note,
                BASE_NOW_MS.saturating_add(idx as u64),
                &mod_key,
            )
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            closure_log
                .close(
                    signed_closure,
                    &authority,
                    &report_log,
                    BASE_NOW_MS.saturating_add(idx as u64),
                    Some(dir.path()),
                )
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        }

        let reloaded = ClosureLog::load(dir.path())
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&reloaded, &closure_log);
        for (idx, fact) in reloaded.facts().iter().enumerate() {
            prop_assert_eq!(fact.sequence, (idx as u64) + 1);
        }
    }
}
