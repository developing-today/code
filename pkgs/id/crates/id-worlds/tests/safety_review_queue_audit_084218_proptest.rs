//! Audit and property-based tests for `id_worlds::safety_review_queue` (Refs #20785).
//!
//! Covers `ClosureLog::close` error precedence and atomic refusal, closed-report
//! ordering by closure sequence (independent of report filing time), open-report
//! tie-breaking and empty `QueuePolicy` fallback, `ClosureLog::load` blank-line
//! tolerance and non-file path behavior, `ReviewQueue::rebuild_with_appeals`
//! parity with `rebuild`, `MAX_CLOSURE_NOTE_BYTES` exact boundary with `\n`/`\t`
//! vs `\r`, and strict `serde(deny_unknown_fields)` on `QueuePolicy` and
//! `ClosureFact`.

use std::collections::BTreeSet;
use std::fs;

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::AppealLog;
use id_worlds::safety_report::{HostedScope, ReportLog, ReportReason, ReportTarget, SignedReport};
use id_worlds::safety_review_queue::{
    CLOSURES_FILE, ClosureDecision, ClosureFact, ClosureLog, MAX_CLOSURE_NOTE_BYTES, Moderators,
    QueueError, QueueItems, QueuePolicy, ReviewQueue, SignedClosure,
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

fn hosted_scope() -> Result<HostedScope, String> {
    let mut scope = HostedScope::new();
    scope
        .host("world-alpha", &Records::new())
        .map_err(|err| format!("{err}"))?;
    Ok(scope)
}

#[derive(Default)]
struct SetItems {
    ids: BTreeSet<String>,
}

impl QueueItems for SetItems {
    fn holds(&self, id: &str) -> bool {
        self.ids.contains(id)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Verifies `ClosureLog::close` refusal precedence (`Malformed`/`Signature` >
    /// `NotModerator` > `UnknownReport` > `AlreadyClosed`) and guarantees that
    /// no refused call mutates the log.
    #[test]
    fn prop_closure_log_close_precedence_and_atomic_refusal(
        known_bytes in any::<[u8; 32]>(),
        unknown_bytes in any::<[u8; 32]>(),
        mod_seed in 1_u8..120_u8,
        outsider_seed in 121_u8..240_u8,
        decision in decision_strategy(),
        now_ms in 1_000_u64..10_000_000_u64,
    ) {
        prop_assume!(known_bytes != unknown_bytes);
        let known_id = encode_hex(&known_bytes);
        let unknown_id = encode_hex(&unknown_bytes);

        let mod_key = SigningKey::from_bytes(&[mod_seed; 32]);
        let outsider_key = SigningKey::from_bytes(&[outsider_seed; 32]);
        let authority = Moderators::new([mod_key.verifying_key()]);

        let mut items = SetItems::default();
        items.ids.insert(known_id.clone());

        let mut log = ClosureLog::new();

        // 1. NotModerator beats UnknownReport.
        let outsider_unknown = SignedClosure::sign(
            &unknown_id,
            decision,
            "outsider attempt",
            now_ms,
            &outsider_key,
        )
        .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let err_not_mod = log.close(outsider_unknown, &authority, &items, now_ms, None);
        prop_assert!(matches!(err_not_mod, Err(QueueError::NotModerator(_))));
        prop_assert!(log.is_empty());

        // 2. Tampered signature beats NotModerator.
        let mut tampered = SignedClosure::sign(
            &unknown_id,
            decision,
            "tampered",
            now_ms,
            &outsider_key,
        )
        .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        tampered.closure.push(' ');
        let err_sig = log.close(tampered, &authority, &items, now_ms, None);
        prop_assert_eq!(err_sig, Err(QueueError::Signature));
        prop_assert!(log.is_empty());

        // 3. Authorized moderator closing unknown report gets UnknownReport.
        let mod_unknown = SignedClosure::sign(&unknown_id, decision, "", now_ms, &mod_key)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let err_unknown = log.close(mod_unknown, &authority, &items, now_ms, None);
        prop_assert_eq!(err_unknown, Err(QueueError::UnknownReport(unknown_id)));
        prop_assert!(log.is_empty());

        // 4. First valid close succeeds with sequence 1.
        let first_close = SignedClosure::sign(&known_id, decision, "ok", now_ms, &mod_key)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let fact = log
            .close(first_close, &authority, &items, now_ms, None)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(fact.sequence, 1);
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.closure_of(&known_id), Some(&fact));

        // 5. Second valid close for the same report returns AlreadyClosed and leaves log unchanged.
        let dup_close = SignedClosure::sign(
            &known_id,
            ClosureDecision::Duplicate,
            "again",
            now_ms.saturating_add(1),
            &mod_key,
        )
        .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let err_dup = log.close(dup_close, &authority, &items, now_ms.saturating_add(1), None);
        prop_assert_eq!(err_dup, Err(QueueError::AlreadyClosed(known_id.clone())));
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.closure_of(&known_id), Some(&fact));
    }

    /// Closed reports in `ReviewQueue::rebuild` are ordered strictly by closure
    /// sequence (the order decisions were logged), independent of filing time
    /// or reason, and `rebuild_with_appeals` with an empty `AppealLog` matches
    /// `rebuild` exactly.
    #[test]
    fn prop_closed_order_follows_closure_sequence_and_empty_appeals_parity(
        reasons in prop::collection::vec(reason_strategy(), 3..=3),
        reverse_close in any::<bool>(),
        decision in decision_strategy(),
    ) {
        let scope = hosted_scope().map_err(TestCaseError::fail)?;
        let reporter = SigningKey::from_bytes(&[11_u8; 32]);
        let moderator = SigningKey::from_bytes(&[22_u8; 32]);
        let authority = Moderators::new([moderator.verifying_key()]);

        let mut reports = ReportLog::new();
        let mut ids = Vec::new();
        for (idx, reason) in reasons.iter().enumerate() {
            let offset = u64::try_from(idx).unwrap_or(0);
            let signed = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "world-alpha".to_owned(),
                },
                *reason,
                &format!("detail-{idx}"),
                BASE_NOW_MS.saturating_sub(offset.saturating_mul(1_000)),
                &reporter,
            )
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            let fact = reports
                .file(signed, &scope, BASE_NOW_MS, None)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            ids.push(fact.id);
        }

        let mut close_order = vec![ids[0].clone(), ids[2].clone()];
        if reverse_close {
            close_order.reverse();
        }
        let open_id = ids[1].clone();

        let mut closures = ClosureLog::new();
        for (step, id) in close_order.iter().enumerate() {
            let ts = BASE_NOW_MS.saturating_add(u64::try_from(step).unwrap_or(0));
            let signed = SignedClosure::sign(id, decision, "", ts, &moderator)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            closures
                .close(signed, &authority, &reports, ts, None)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        }

        let policy = QueuePolicy::default();
        let queue = ReviewQueue::rebuild(&reports, &closures, &policy)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        prop_assert_eq!(queue.open().len(), 1);
        prop_assert_eq!(&queue.open()[0].fact.id, &open_id);
        prop_assert!(queue.open()[0].closure.is_none());

        let closed_ids: Vec<String> = queue.closed().iter().map(|i| i.fact.id.clone()).collect();
        prop_assert_eq!(closed_ids, close_order);
        prop_assert!(queue.closed().iter().all(|i| i.closure.is_some()));

        let with_appeals =
            ReviewQueue::rebuild_with_appeals(&reports, &AppealLog::new(), &closures, &policy)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&with_appeals, &queue);
        prop_assert!(with_appeals.open_appeals().is_empty());
        prop_assert!(with_appeals.closed_appeals().is_empty());
    }

    /// With an empty `QueuePolicy`, all reasons share the fallback rank and
    /// open reports sort strictly by `(filed_at_ms, fact.sequence)`.
    #[test]
    fn prop_empty_policy_sorts_open_reports_by_filed_at_then_sequence(
        offsets in prop::collection::vec(0_u64..10_u64, 2..=5),
        reasons in prop::collection::vec(reason_strategy(), 5..=5),
    ) {
        let scope = hosted_scope().map_err(TestCaseError::fail)?;
        let reporter = SigningKey::from_bytes(&[33_u8; 32]);
        let mut reports = ReportLog::new();

        for (idx, offset) in offsets.iter().enumerate() {
            let reason = reasons[idx % reasons.len()];
            let signed = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "world-alpha".to_owned(),
                },
                reason,
                &format!("msg-{idx}"),
                BASE_NOW_MS.saturating_sub(offset.saturating_mul(100)),
                &reporter,
            )
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            reports
                .file(signed, &scope, BASE_NOW_MS, None)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        }

        let empty_policy = QueuePolicy {
            reason_order: Vec::new(),
        };
        let queue = ReviewQueue::rebuild(&reports, &ClosureLog::new(), &empty_policy)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        prop_assert_eq!(queue.open().len(), offsets.len());
        for pair in queue.open().windows(2) {
            let lhs = (pair[0].report.filed_at_ms, pair[0].fact.sequence);
            let rhs = (pair[1].report.filed_at_ms, pair[1].fact.sequence);
            prop_assert!(lhs <= rhs);
        }
    }

    /// `SignedClosure::sign` accepts exact `MAX_CLOSURE_NOTE_BYTES` notes with
    /// `\n` and `\t`, and rejects `MAX_CLOSURE_NOTE_BYTES + 1` and `\r`.
    #[test]
    fn prop_note_length_boundary_and_carriage_return_rejection(
        id_bytes in any::<[u8; 32]>(),
        decision in decision_strategy(),
        decided_at_ms in any::<u64>(),
    ) {
        let report_id = encode_hex(&id_bytes);
        let moderator = SigningKey::from_bytes(&[44_u8; 32]);

        let mut max_note = String::with_capacity(MAX_CLOSURE_NOTE_BYTES);
        max_note.push('\n');
        max_note.push('\t');
        while max_note.len() < MAX_CLOSURE_NOTE_BYTES {
            max_note.push('x');
        }
        let signed = SignedClosure::sign(&report_id, decision, &max_note, decided_at_ms, &moderator)
            .map_err(|e| TestCaseError::fail(format!("exact max note failed: {e}")))?;
        let verified = signed
            .verify()
            .map_err(|e| TestCaseError::fail(format!("verify exact max note failed: {e}")))?;
        prop_assert_eq!(verified.note.len(), MAX_CLOSURE_NOTE_BYTES);

        let mut over_note = max_note;
        over_note.push('y');
        let over_err = SignedClosure::sign(&report_id, decision, &over_note, decided_at_ms, &moderator);
        prop_assert!(matches!(over_err, Err(QueueError::Malformed(_))));

        let cr_err = SignedClosure::sign(&report_id, decision, "line1\r\nline2", decided_at_ms, &moderator);
        prop_assert!(matches!(cr_err, Err(QueueError::Malformed(_))));
    }
}

#[test]
fn closure_log_load_ignores_blank_lines_and_pins_non_file_behavior() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|e| format!("{e}"))?;
    let missing_sub = dir.path().join("does-not-exist");
    let empty = ClosureLog::load(&missing_sub).map_err(|e| format!("{e}"))?;
    if !empty.is_empty() {
        return Err("missing directory should load as empty log".to_owned());
    }

    let moderator = SigningKey::from_bytes(&[55_u8; 32]);
    let authority = Moderators::new([moderator.verifying_key()]);
    let report_id = encode_hex(&[0xAB_u8; 32]);
    let mut items = SetItems::default();
    items.ids.insert(report_id.clone());

    let mut log = ClosureLog::new();
    let signed = SignedClosure::sign(
        &report_id,
        ClosureDecision::Actioned,
        "resolved",
        BASE_NOW_MS,
        &moderator,
    )
    .map_err(|e| format!("{e}"))?;
    log.close(signed, &authority, &items, BASE_NOW_MS, Some(dir.path()))
        .map_err(|e| format!("{e}"))?;

    // Interleave blank/whitespace lines; ClosureLog::load must skip them cleanly.
    let file_path = dir.path().join(CLOSURES_FILE);
    let original = fs::read_to_string(&file_path).map_err(|e| format!("{e}"))?;
    fs::write(&file_path, format!("\n   \n{original}\n\t\n")).map_err(|e| format!("{e}"))?;
    let reloaded = ClosureLog::load(dir.path()).map_err(|e| format!("{e}"))?;
    if reloaded != log {
        return Err("reloaded log differed after blank-line interleaving".to_owned());
    }

    // Pin current `!path.is_file()` behavior when `closures.jsonl` is a directory.
    let dir_case = tempfile::tempdir().map_err(|e| format!("{e}"))?;
    fs::create_dir(dir_case.path().join(CLOSURES_FILE)).map_err(|e| format!("{e}"))?;
    let loaded_dir = ClosureLog::load(dir_case.path()).map_err(|e| format!("{e}"))?;
    if !loaded_dir.is_empty() {
        return Err(
            "expected empty log for directory closures.jsonl under current !is_file check"
                .to_owned(),
        );
    }

    // Confirm deny_unknown_fields on QueuePolicy and ClosureFact.
    let bad_policy = serde_json::json!({
        "reason_order": ["abuse"],
        "extra": true
    });
    if serde_json::from_value::<QueuePolicy>(bad_policy).is_ok() {
        return Err("QueuePolicy accepted unknown field".to_owned());
    }
    let bad_fact = serde_json::json!({
        "sequence": 1,
        "logged_at_ms": 1,
        "signed": { "closure": "{}", "signature": "00" },
        "extra": true
    });
    if serde_json::from_value::<ClosureFact>(bad_fact).is_ok() {
        return Err("ClosureFact accepted unknown field".to_owned());
    }

    Ok(())
}
