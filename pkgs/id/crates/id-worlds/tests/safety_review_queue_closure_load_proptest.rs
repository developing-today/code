//! Complementary property-based tests for `id_worlds::safety_review_queue` (Refs #20785).
//!
//! Covers `SignedClosure::verify` bounds, duplicate-key, unknown-field, and malformed-hex
//! rejection; `ClosureLog::load` sequence-gap, duplicate-closure, signature-tampering, and
//! non-retroactive moderator revocation invariants; `ReviewQueue` free-text detail non-influence
//! and partial/duplicate `QueuePolicy` ranking; and `QueueItems` tuple composition with
//! refused-close log immutability.

use std::collections::BTreeSet;
use std::fs;

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{HostedScope, ReportLog, ReportReason, ReportTarget, SignedReport};
use id_worlds::safety_review_queue::{
    CLOSURES_FILE, ClosureDecision, ClosureFact, ClosureLog, MAX_CLOSURE_BYTES,
    MAX_CLOSURE_NOTE_BYTES, Moderators, QueueError, QueueItems, QueuePolicy, ReviewQueue,
    SignedClosure,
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
        .map_err(|e| format!("{e}"))?;
    scope
        .host("world-beta", &Records::new())
        .map_err(|e| format!("{e}"))?;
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
    #[test]
    fn prop_signed_closure_rejects_oversized_duplicate_keys_unknown_fields_and_bad_hex(
        id_bytes in any::<[u8; 32]>(),
        decision in decision_strategy(),
        decided_at_ms in any::<u64>(),
        key_byte in 1u8..=250u8,
        extra_pad in 1usize..64usize,
    ) {
        let report_id = encode_hex(&id_bytes);
        let moderator = SigningKey::from_bytes(&[key_byte; 32]);
        let mod_hex = encode_hex(&moderator.verifying_key().to_bytes());

        // Exact boundary note length succeeds; +1 byte fails with Malformed.
        let max_note = "n".repeat(MAX_CLOSURE_NOTE_BYTES);
        let at_limit = SignedClosure::sign(&report_id, decision, &max_note, decided_at_ms, &moderator)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let verified = at_limit
            .verify()
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(verified.note.len(), MAX_CLOSURE_NOTE_BYTES);

        let over_note = "n".repeat(MAX_CLOSURE_NOTE_BYTES.saturating_add(1));
        prop_assert!(matches!(
            SignedClosure::sign(&report_id, decision, &over_note, decided_at_ms, &moderator),
            Err(QueueError::Malformed(_))
        ));

        // Oversized closure JSON exceeding MAX_CLOSURE_BYTES is rejected as Malformed.
        let oversized = SignedClosure {
            closure: " ".repeat(MAX_CLOSURE_BYTES.saturating_add(extra_pad)),
            signature: at_limit.signature.clone(),
        };
        prop_assert!(matches!(oversized.verify(), Err(QueueError::Malformed(_))));

        // Duplicate JSON keys inside SignedClosure.closure are rejected as Malformed.
        let dup_json = format!(
            "{{\"moderator\":\"{mod_hex}\",\"report_id\":\"{report_id}\",\"decision\":\"no_action\",\"decision\":\"actioned\",\"decided_at_ms\":{decided_at_ms}}}"
        );
        let dup_signed = SignedClosure {
            closure: dup_json,
            signature: at_limit.signature.clone(),
        };
        prop_assert!(matches!(dup_signed.verify(), Err(QueueError::Malformed(_))));

        // Unknown JSON fields are rejected by #[serde(deny_unknown_fields)].
        let unknown_json = format!(
            "{{\"moderator\":\"{mod_hex}\",\"report_id\":\"{report_id}\",\"decision\":\"no_action\",\"decided_at_ms\":{decided_at_ms},\"extra\":true}}"
        );
        let unknown_signed = SignedClosure {
            closure: unknown_json,
            signature: at_limit.signature.clone(),
        };
        prop_assert!(matches!(unknown_signed.verify(), Err(QueueError::Malformed(_))));

        // Bad hex in signature returns QueueError::Signature.
        let bad_sig = SignedClosure {
            closure: at_limit.closure,
            signature: "zz".repeat(64),
        };
        prop_assert_eq!(bad_sig.verify(), Err(QueueError::Signature));
    }

    #[test]
    fn prop_closure_log_load_rejects_sequence_gaps_duplicates_and_tampering(
        decisions in prop::collection::vec(decision_strategy(), 2..6),
        gap_delta in 1u64..10u64,
        key_byte in 10u8..200u8,
    ) {
        let scope = hosted_scope().map_err(TestCaseError::fail)?;
        let dir = tempfile::tempdir().map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let mod_key = SigningKey::from_bytes(&[key_byte; 32]);
        let authority = Moderators::new([mod_key.verifying_key()]);

        let mut report_log = ReportLog::new();
        let mut closure_log = ClosureLog::new();
        let mut persisted_facts = Vec::new();

        for (idx, decision) in decisions.iter().enumerate() {
            let reporter_byte = u8::try_from(idx).unwrap_or(0).saturating_add(1);
            let reporter = SigningKey::from_bytes(&[reporter_byte; 32]);
            let signed_report = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "world-alpha".to_owned(),
                },
                ReportReason::Abuse,
                "",
                BASE_NOW_MS.saturating_sub(u64::try_from(idx).unwrap_or(0)),
                &reporter,
            )
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            let rfact = report_log
                .file(signed_report, &scope, BASE_NOW_MS, None)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            let signed_closure = SignedClosure::sign(
                &rfact.id,
                *decision,
                "audited",
                BASE_NOW_MS,
                &mod_key,
            )
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            let cfact = closure_log
                .close(signed_closure, &authority, &report_log, BASE_NOW_MS, Some(dir.path()))
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            persisted_facts.push(cfact);
        }

        // Clean reload succeeds even without any moderator authority parameter (non-retroactive revocation).
        let reloaded = ClosureLog::load(dir.path())
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&reloaded, &closure_log);

        // Sequence gap on the last line is rejected as Malformed.
        let gap_dir = tempfile::tempdir().map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let mut gap_facts = persisted_facts.clone();
        if let Some(last) = gap_facts.last_mut() {
            last.sequence = last.sequence.saturating_add(gap_delta);
        }
        let mut gap_lines = String::new();
        for f in &gap_facts {
            let line = serde_json::to_string(f).map_err(|e| TestCaseError::fail(format!("{e}")))?;
            gap_lines.push_str(&line);
            gap_lines.push('\n');
        }
        fs::write(gap_dir.path().join(CLOSURES_FILE), gap_lines)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(matches!(ClosureLog::load(gap_dir.path()), Err(QueueError::Malformed(_))));

        // Duplicate closure for the first report (with valid consecutive sequence) is rejected as AlreadyClosed.
        let dup_dir = tempfile::tempdir().map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let mut dup_facts = persisted_facts.clone();
        if let Some(first) = persisted_facts.first() {
            let next_seq = u64::try_from(dup_facts.len()).unwrap_or(0).saturating_add(1);
            dup_facts.push(ClosureFact {
                sequence: next_seq,
                logged_at_ms: first.logged_at_ms,
                signed: first.signed.clone(),
            });
        }
        let mut dup_lines = String::new();
        for f in &dup_facts {
            let line = serde_json::to_string(f).map_err(|e| TestCaseError::fail(format!("{e}")))?;
            dup_lines.push_str(&line);
            dup_lines.push('\n');
        }
        fs::write(dup_dir.path().join(CLOSURES_FILE), dup_lines)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(matches!(ClosureLog::load(dup_dir.path()), Err(QueueError::AlreadyClosed(_))));

        // Tampered signature on the first line is rejected as QueueError::Signature.
        let bad_dir = tempfile::tempdir().map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let mut bad_facts = persisted_facts;
        if let Some(first) = bad_facts.first_mut() {
            let repl = if first.signed.signature.starts_with('0') { "1" } else { "0" };
            first.signed.signature.replace_range(0..1, repl);
        }
        let mut bad_lines = String::new();
        for f in &bad_facts {
            let line = serde_json::to_string(f).map_err(|e| TestCaseError::fail(format!("{e}")))?;
            bad_lines.push_str(&line);
            bad_lines.push('\n');
        }
        fs::write(bad_dir.path().join(CLOSURES_FILE), bad_lines)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(ClosureLog::load(bad_dir.path()), Err(QueueError::Signature));
    }

    #[test]
    fn prop_review_queue_ignores_detail_text_and_ranks_partial_duplicate_policies(
        entries in prop::collection::vec(
            (reason_strategy(), 0u64..5_000u64, "[a-zA-Z0-9 _-]{0,48}", "[a-zA-Z0-9 _-]{0,48}"),
            1..8,
        ),
        policy_reasons in prop::collection::vec(reason_strategy(), 0..6),
    ) {
        let scope = hosted_scope().map_err(TestCaseError::fail)?;
        let mut log_a = ReportLog::new();
        let mut log_b = ReportLog::new();

        for (idx, (reason, offset_ms, detail_a, detail_b)) in entries.iter().enumerate() {
            let reporter_byte = u8::try_from(idx).unwrap_or(0).saturating_add(30);
            let reporter = SigningKey::from_bytes(&[reporter_byte; 32]);
            let filed_at = BASE_NOW_MS.saturating_sub(*offset_ms);
            let signed_a = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "world-alpha".to_owned(),
                },
                *reason,
                detail_a,
                filed_at,
                &reporter,
            )
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            let signed_b = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "world-alpha".to_owned(),
                },
                *reason,
                detail_b,
                filed_at,
                &reporter,
            )
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            log_a
                .file(signed_a, &scope, BASE_NOW_MS, None)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
            log_b
                .file(signed_b, &scope, BASE_NOW_MS, None)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        }

        let policy = QueuePolicy {
            reason_order: policy_reasons.clone(),
        };
        let empty_closures = ClosureLog::new();
        let queue_a = ReviewQueue::rebuild(&log_a, &empty_closures, &policy)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let queue_b = ReviewQueue::rebuild(&log_b, &empty_closures, &policy)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        // Free-text detail never affects ordering: sequence order of open items is identical.
        let seqs_a: Vec<u64> = queue_a.open().iter().map(|item| item.fact.sequence).collect();
        let seqs_b: Vec<u64> = queue_b.open().iter().map(|item| item.fact.sequence).collect();
        prop_assert_eq!(seqs_a, seqs_b);

        // Listed reasons strictly precede unlisted reasons; first occurrence wins for duplicates.
        let first_rank = |r: ReportReason| {
            policy_reasons
                .iter()
                .position(|listed| *listed == r)
                .unwrap_or(policy_reasons.len())
        };
        for pair in queue_a.open().windows(2) {
            if let [x, y] = pair {
                let kx = (first_rank(x.report.reason), x.report.filed_at_ms, x.fact.sequence);
                let ky = (first_rank(y.report.reason), y.report.filed_at_ms, y.fact.sequence);
                prop_assert!(kx <= ky);
            }
        }
    }

    #[test]
    fn prop_queue_items_tuple_composition_and_refused_close_immutability(
        left_byte in 1u8..120u8,
        right_byte in 121u8..240u8,
        missing_byte in 241u8..=254u8,
        decision in decision_strategy(),
    ) {
        let left_id = encode_hex(&[left_byte; 32]);
        let right_id = encode_hex(&[right_byte; 32]);
        let missing_id = encode_hex(&[missing_byte; 32]);

        let mut left = SetItems::default();
        left.ids.insert(left_id.clone());
        let mut right = SetItems::default();
        right.ids.insert(right_id.clone());
        let combined = (&left, &right);

        prop_assert!(combined.holds(&left_id));
        prop_assert!(combined.holds(&right_id));
        prop_assert!(!combined.holds(&missing_id));

        let mod_key = SigningKey::from_bytes(&[77; 32]);
        let outsider = SigningKey::from_bytes(&[78; 32]);
        let authority = Moderators::new([mod_key.verifying_key()]);
        let mut log = ClosureLog::new();

        // Refused close for missing id leaves log empty.
        let missing_closure = SignedClosure::sign(&missing_id, decision, "", BASE_NOW_MS, &mod_key)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(matches!(
            log.close(missing_closure, &authority, &combined, BASE_NOW_MS, None),
            Err(QueueError::UnknownReport(_))
        ));
        prop_assert!(log.is_empty());

        // Close left_id and right_id via tuple QueueItems.
        let c_left = SignedClosure::sign(&left_id, decision, "left", BASE_NOW_MS, &mod_key)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let c_right = SignedClosure::sign(&right_id, decision, "right", BASE_NOW_MS, &mod_key)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        log.close(c_left, &authority, &combined, BASE_NOW_MS, None)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        log.close(c_right, &authority, &combined, BASE_NOW_MS, None)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(log.len(), 2);

        // Unauthorized attempt leaves log identical.
        let before = log.clone();
        let unauth = SignedClosure::sign(&left_id, decision, "bad", BASE_NOW_MS, &outsider)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(matches!(
            log.close(unauth, &authority, &combined, BASE_NOW_MS, None),
            Err(QueueError::NotModerator(_))
        ));
        prop_assert_eq!(log, before);
    }
}
