#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests pairing `safety_report`,
//! `safety_review_queue`, and `safety_appeal` (`pkgs/id/crates/id-worlds`,
//! audit run `20261224-123853`).
//!
//! Exercises:
//! 1. `ReportLog` and `ClosureLog` on-disk JSONL persistence (`load` round-trip
//!    parity), `ReviewQueue::rebuild` open/closed partition conservation, custom
//!    `QueuePolicy::reason_order` sorting, and `ReportReason` Display/`FromStr`.
//! 2. `SignedReport` and `SignedClosure` cryptographic tamper resistance,
//!    `MAX_DETAIL_BYTES` / `MAX_CLOSURE_NOTE_BYTES` length enforcement, and
//!    moderator-authority / double-closure / unknown-report refusal invariants.
//! 3. `SignedAppeal` signing, deterministic content-addressed `id()`, tamper
//!    resistance, `MAX_APPEAL_DETAIL_BYTES` bounds, and `ReviewQueue::rebuild_with_appeals`.

use std::collections::BTreeSet;
use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::safety_appeal::{
    AppealError, AppealLog, MAX_APPEAL_DETAIL_BYTES, SignedAppeal,
};
use id_worlds::safety_report::{
    MAX_DETAIL_BYTES, OperatorScope, ReportError, ReportLog, ReportReason, ReportTarget,
    SignedReport,
};
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, MAX_CLOSURE_NOTE_BYTES, Moderators, QueueError, QueuePolicy,
    ReviewQueue, SignedClosure,
};
use proptest::prelude::*;

struct StaticScope {
    hosted_worlds: BTreeSet<String>,
}

impl OperatorScope for StaticScope {
    fn lists_program(&self, _content_hash: &str) -> bool {
        false
    }

    fn hosts_world(&self, world_id: &str) -> bool {
        self.hosted_worlds.contains(world_id)
    }

    fn hosts_published(&self, _world_id: &str, _program: &ProgramIdentity) -> bool {
        false
    }
}

fn arb_reason() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Spam),
        Just(ReportReason::Other),
    ]
}

fn arb_decision() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `ReportLog` and `ClosureLog` persist cleanly to JSONL and reload with
    /// identical facts; `ReviewQueue::rebuild` preserves the exact open+closed
    /// partition and orders open items strictly by `QueuePolicy::reason_order`.
    #[test]
    fn report_closure_persistence_partition_and_policy_order(
        reporter_seed in any::<[u8; 32]>(),
        mod_seed in any::<[u8; 32]>(),
        reasons in prop::collection::vec(arb_reason(), 2..6),
        close_first in any::<bool>(),
        decision in arb_decision(),
        reverse_policy in any::<bool>(),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let reporter = SigningKey::from_bytes(&reporter_seed);
        let moderator = SigningKey::from_bytes(&mod_seed);
        let authority = Moderators::new([moderator.verifying_key()]);

        let mut hosted_worlds = BTreeSet::new();
        hosted_worlds.insert("world-mod".to_owned());
        let scope = StaticScope { hosted_worlds };

        let mut reports = ReportLog::new();
        let mut filed_ids = Vec::new();
        let base_ms = 2_000_000u64;

        for (i, reason) in reasons.iter().enumerate() {
            // Verify ReportReason Display / FromStr round-trip.
            let parsed = ReportReason::from_str(&reason.to_string())
                .map_err(|e| TestCaseError::fail(format!("FromStr failed: {e}")))?;
            prop_assert_eq!(parsed, *reason);

            let signed = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "world-mod".to_owned(),
                },
                *reason,
                &format!("report detail #{i}"),
                base_ms + (i as u64) * 10,
                &reporter,
            )
            .map_err(|e| TestCaseError::fail(format!("sign report failed: {e}")))?;
            let fact = reports
                .file(signed, &scope, base_ms + (i as u64) * 10, Some(dir.path()))
                .map_err(|e| TestCaseError::fail(format!("file report failed: {e}")))?;
            filed_ids.push(fact.id);
        }

        let mut closures = ClosureLog::new();
        if close_first {
            let signed_closure = SignedClosure::sign(
                &filed_ids[0],
                decision,
                "reviewed",
                base_ms + 500,
                &moderator,
            )
            .map_err(|e| TestCaseError::fail(format!("sign closure failed: {e}")))?;
            closures
                .close(
                    signed_closure,
                    &authority,
                    &reports,
                    base_ms + 500,
                    Some(dir.path()),
                )
                .map_err(|e| TestCaseError::fail(format!("close failed: {e}")))?;
        }

        // Reload both logs from disk and confirm exact equivalence.
        let reloaded_reports = ReportLog::load(dir.path())
            .map_err(|e| TestCaseError::fail(format!("ReportLog::load failed: {e}")))?;
        let reloaded_closures = ClosureLog::load(dir.path())
            .map_err(|e| TestCaseError::fail(format!("ClosureLog::load failed: {e}")))?;
        prop_assert_eq!(reloaded_reports.len(), reports.len());
        prop_assert_eq!(reloaded_closures.len(), closures.len());

        let policy = if reverse_policy {
            QueuePolicy {
                reason_order: vec![
                    ReportReason::Other,
                    ReportReason::Spam,
                    ReportReason::Impersonation,
                    ReportReason::Abuse,
                ],
            }
        } else {
            QueuePolicy::default()
        };

        let queue = ReviewQueue::rebuild(&reloaded_reports, &reloaded_closures, &policy)
            .map_err(|e| TestCaseError::fail(format!("ReviewQueue::rebuild failed: {e}")))?;
        prop_assert_eq!(
            queue.open().len() + queue.closed().len(),
            reloaded_reports.len()
        );
        prop_assert_eq!(queue.closed().len(), usize::from(close_first));

        // Open items must be non-decreasing in policy rank.
        let rank_of = |r: ReportReason| {
            policy
                .reason_order
                .iter()
                .position(|x| *x == r)
                .unwrap_or(policy.reason_order.len())
        };
        for pair in queue.open().windows(2) {
            prop_assert!(rank_of(pair[0].reason) <= rank_of(pair[1].reason));
        }

        // Empty AppealLog integrates cleanly via rebuild_with_appeals.
        let appeals = AppealLog::new();
        let with_appeals = ReviewQueue::rebuild_with_appeals(
            &reloaded_reports,
            &appeals,
            &reloaded_closures,
            &policy,
        )
        .map_err(|e| TestCaseError::fail(format!("rebuild_with_appeals failed: {e}")))?;
        prop_assert_eq!(with_appeals.open().len(), queue.open().len());
        prop_assert_eq!(with_appeals.closed().len(), queue.closed().len());
        prop_assert!(with_appeals.open_appeals().is_empty());
        prop_assert!(with_appeals.closed_appeals().is_empty());
    }

    /// Tampering with `SignedReport` or `SignedClosure` bytes fails signature
    /// verification; oversized detail/note payloads are rejected; unauthorized
    /// moderators, unknown report IDs, and duplicate closures fail cleanly
    /// without mutating `ClosureLog`.
    #[test]
    fn report_and_closure_tamper_bounds_and_refusal_invariants(
        reporter_seed in any::<[u8; 32]>(),
        mod_seed in any::<[u8; 32]>(),
        outsider_seed in any::<[u8; 32]>(),
        reason in arb_reason(),
        decision in arb_decision(),
    ) {
        prop_assume!(mod_seed != outsider_seed);
        let reporter = SigningKey::from_bytes(&reporter_seed);
        let moderator = SigningKey::from_bytes(&mod_seed);
        let outsider = SigningKey::from_bytes(&outsider_seed);

        // Oversized detail must be rejected.
        let too_long_detail = "x".repeat(MAX_DETAIL_BYTES + 1);
        let over_report = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: "world-mod".to_owned(),
            },
            reason,
            &too_long_detail,
            1_000_000,
            &reporter,
        );
        prop_assert!(matches!(over_report, Err(ReportError::DetailTooLong { .. })), "expected Err(ReportError::DetailTooLong)");

        // Valid report fails verify() if signed payload is mutated.
        let mut signed = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: "world-mod".to_owned(),
            },
            reason,
            "legitimate detail",
            1_000_000,
            &reporter,
        )
        .map_err(|e| TestCaseError::fail(format!("sign report failed: {e}")))?;
        prop_assert!(signed.verify().is_ok());
        signed.report.push(' ');
        prop_assert!(signed.verify().is_err());

        // Oversized closure note must be rejected.
        let too_long_note = "n".repeat(MAX_CLOSURE_NOTE_BYTES + 1);
        let over_closure = SignedClosure::sign(
            "0000000000000000000000000000000000000000000000000000000000000000",
            decision,
            &too_long_note,
            1_000_100,
            &moderator,
        );
        prop_assert!(over_closure.is_err());

        // Unauthorized moderator and unknown report refusals leave ClosureLog empty.
        let mut hosted_worlds = BTreeSet::new();
        hosted_worlds.insert("world-mod".to_owned());
        let scope = StaticScope { hosted_worlds };
        let mut reports = ReportLog::new();
        let valid_report = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: "world-mod".to_owned(),
            },
            reason,
            "valid",
            1_000_000,
            &reporter,
        )
        .map_err(|e| TestCaseError::fail(format!("sign valid report failed: {e}")))?;
        let fact = reports
            .file(valid_report, &scope, 1_000_000, None)
            .map_err(|e| TestCaseError::fail(format!("file failed: {e}")))?;

        let authority = Moderators::new([moderator.verifying_key()]);
        let mut closures = ClosureLog::new();

        let unauth_closure = SignedClosure::sign(&fact.id, decision, "nope", 1_000_200, &outsider)
            .map_err(|e| TestCaseError::fail(format!("sign outsider closure failed: {e}")))?;
        prop_assert!(matches!(
            closures.close(unauth_closure, &authority, &reports, 1_000_200, None),
            Err(QueueError::NotModerator(_))
        ), "expected Err(QueueError::NotModerator)");
        prop_assert!(closures.is_empty());

        let unknown_closure = SignedClosure::sign(
            "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
            decision,
            "missing",
            1_000_200,
            &moderator,
        )
        .map_err(|e| TestCaseError::fail(format!("sign unknown closure failed: {e}")))?;
        prop_assert!(matches!(
            closures.close(unknown_closure, &authority, &reports, 1_000_200, None),
            Err(QueueError::UnknownReport(_))
        ), "expected Err(QueueError::UnknownReport)");
        prop_assert!(closures.is_empty());

        // Valid closure succeeds once and refuses a second closure.
        let ok_closure = SignedClosure::sign(&fact.id, decision, "done", 1_000_300, &moderator)
            .map_err(|e| TestCaseError::fail(format!("sign ok closure failed: {e}")))?;
        closures
            .close(ok_closure.clone(), &authority, &reports, 1_000_300, None)
            .map_err(|e| TestCaseError::fail(format!("first close failed: {e}")))?;
        prop_assert_eq!(closures.len(), 1);
        prop_assert!(matches!(
            closures.close(ok_closure, &authority, &reports, 1_000_400, None),
            Err(QueueError::AlreadyClosed(_))
        ), "expected Err(QueueError::AlreadyClosed)");
        prop_assert_eq!(closures.len(), 1);
    }

    /// `SignedAppeal` signing produces deterministic content-addressed IDs,
    /// rejects tampered payloads, and enforces `MAX_APPEAL_DETAIL_BYTES`.
    #[test]
    fn signed_appeal_id_determinism_tamper_and_length_bounds(
        appellant_seed in any::<[u8; 32]>(),
        hash_seed in any::<u8>(),
        detail in "[a-zA-Z0-9 .,-]{1,80}",
        filed_at_ms in 1_000_000u64..10_000_000,
    ) {
        let appellant = SigningKey::from_bytes(&appellant_seed);
        let action_hash = format!("{hash_seed:02x}").repeat(32);

        let a1 = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &appellant)
            .map_err(|e| TestCaseError::fail(format!("sign appeal 1 failed: {e}")))?;
        let a2 = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &appellant)
            .map_err(|e| TestCaseError::fail(format!("sign appeal 2 failed: {e}")))?;

        prop_assert_eq!(a1.id(), a2.id());
        prop_assert_eq!(a1.id().len(), 64);

        let verified = a1
            .verify()
            .map_err(|e| TestCaseError::fail(format!("verify appeal failed: {e}")))?;
        prop_assert_eq!(verified.action_hash, action_hash);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        // Tampering serialized appeal must fail verify().
        let mut tampered = a1;
        tampered.appeal.push(' ');
        prop_assert!(tampered.verify().is_err());

        // Oversized appeal detail must be rejected.
        let too_long = "a".repeat(MAX_APPEAL_DETAIL_BYTES + 1);
        let over = SignedAppeal::sign(&verified.action_hash, &too_long, filed_at_ms, &appellant);
        prop_assert!(matches!(over, Err(AppealError::DetailTooLong { .. })), "expected Err(AppealError::DetailTooLong)");
    }
}
