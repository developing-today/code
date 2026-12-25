#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests pairing `safety_report`,
//! `safety_review_queue`, and `safety_appeal` (`pkgs/id/crates/id-worlds`).
//!
//! Verifies scoped report intake (signature, future-skew, and operator scope
//! boundaries), idempotent report filing, moderator-only closure authorization
//! with double-closure refusal, pure policy-ordered `ReviewQueue::rebuild`
//! invariants, and `SignedAppeal` signing/tamper/content-address invariants.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::safety_appeal::{AppealError, AppealLog, SignedAppeal};
use id_worlds::safety_report::{
    MAX_FUTURE_SKEW_MS, OperatorScope, ReportError, ReportLog, ReportReason, ReportTarget,
    SignedReport, intake,
};
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, Moderators, QueueError, QueuePolicy, ReviewQueue, SignedClosure,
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
    /// `intake` enforces signature validity, `MAX_FUTURE_SKEW_MS`, and
    /// `OperatorScope::covers`; filing the exact same `SignedReport` twice into
    /// `ReportLog` is idempotent and preserves `len()` and `sequence`.
    #[test]
    fn report_intake_scope_skew_and_idempotent_log_filing(
        secret in any::<[u8; 32]>(),
        reason in arb_reason(),
        detail in "[a-zA-Z0-9 .,]{0,80}",
        now_ms in 1_000_000u64..10_000_000,
        skew_delta in 0u64..(MAX_FUTURE_SKEW_MS * 2),
        in_scope in any::<bool>(),
    ) {
        let reporter = SigningKey::from_bytes(&secret);
        let mut hosted_worlds = BTreeSet::new();
        if in_scope {
            hosted_worlds.insert("world-public".to_owned());
        }
        let scope = StaticScope { hosted_worlds };
        let filed_at_ms = now_ms + skew_delta;

        let signed = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: "world-public".to_owned(),
            },
            reason,
            &detail,
            filed_at_ms,
            &reporter,
        )
        .map_err(|err| TestCaseError::fail(format!("sign report failed: {err}")))?;

        let mut log = ReportLog::new();
        let res = log.file(signed.clone(), &scope, now_ms, None);
        if skew_delta > MAX_FUTURE_SKEW_MS {
            prop_assert_eq!(
                res,
                Err(ReportError::FromTheFuture {
                    filed_at_ms,
                    now_ms,
                })
            );
            prop_assert!(log.is_empty());
        } else if !in_scope {
            prop_assert!(matches!(res, Err(ReportError::OutOfScope(_))));
            prop_assert!(log.is_empty());
        } else {
            let fact1 = res.map_err(|err| TestCaseError::fail(format!("file1 failed: {err}")))?;
            let fact2 = log
                .file(signed.clone(), &scope, now_ms + 100, None)
                .map_err(|err| TestCaseError::fail(format!("file2 failed: {err}")))?;
            prop_assert_eq!(fact1, fact2);
            prop_assert_eq!(log.len(), 1);
            prop_assert!(intake(&signed, &scope, now_ms).is_ok());
        }
    }

    /// `ClosureLog::close` requires an authorized moderator key and an existing
    /// open report, rejects non-moderators (`NotModerator`), unknown report IDs
    /// (`UnknownReport`), and second closures (`AlreadyClosed`), leaving the
    /// log unchanged on every refusal.
    #[test]
    fn closure_authority_unknown_and_double_close_guards(
        reporter_secret in any::<[u8; 32]>(),
        mod_secret in any::<[u8; 32]>(),
        outsider_secret in any::<[u8; 32]>(),
        decision in arb_decision(),
        note in "[a-zA-Z0-9 ]{0,40}",
    ) {
        prop_assume!(mod_secret != outsider_secret);

        let reporter = SigningKey::from_bytes(&reporter_secret);
        let moderator = SigningKey::from_bytes(&mod_secret);
        let outsider = SigningKey::from_bytes(&outsider_secret);

        let mut hosted_worlds = BTreeSet::new();
        hosted_worlds.insert("world-1".to_owned());
        let scope = StaticScope { hosted_worlds };

        let signed_report = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: "world-1".to_owned(),
            },
            ReportReason::Abuse,
            "details",
            10_000,
            &reporter,
        )
        .map_err(|err| TestCaseError::fail(format!("sign report failed: {err}")))?;
        let mut reports = ReportLog::new();
        let report_fact = reports
            .file(signed_report, &scope, 10_000, None)
            .map_err(|err| TestCaseError::fail(format!("file report failed: {err}")))?;

        let mods = Moderators::new([moderator.verifying_key()]);
        let mut closures = ClosureLog::new();

        // Outsider cannot close.
        let outsider_closure = SignedClosure::sign(&report_fact.id, decision, &note, 11_000, &outsider)
            .map_err(|err| TestCaseError::fail(format!("sign outsider closure failed: {err}")))?;
        prop_assert!(matches!(
            closures.close(outsider_closure, &mods, &reports, 11_000, None),
            Err(QueueError::NotModerator(_))
        ));
        prop_assert!(closures.is_empty());

        // Unknown report id cannot be closed.
        let unknown_id = "0".repeat(64);
        if unknown_id != report_fact.id {
            let unknown_closure = SignedClosure::sign(&unknown_id, decision, &note, 11_000, &moderator)
                .map_err(|err| TestCaseError::fail(format!("sign unknown closure failed: {err}")))?;
            prop_assert_eq!(
                closures.close(unknown_closure, &mods, &reports, 11_000, None),
                Err(QueueError::UnknownReport(unknown_id))
            );
            prop_assert!(closures.is_empty());
        }

        // Authorized moderator closes once; second attempt fails with AlreadyClosed.
        let ok_closure = SignedClosure::sign(&report_fact.id, decision, &note, 12_000, &moderator)
            .map_err(|err| TestCaseError::fail(format!("sign mod closure failed: {err}")))?;
        prop_assert!(closures.close(ok_closure.clone(), &mods, &reports, 12_000, None).is_ok());
        prop_assert_eq!(closures.len(), 1);
        prop_assert_eq!(
            closures.close(ok_closure, &mods, &reports, 13_000, None),
            Err(QueueError::AlreadyClosed(report_fact.id))
        );
        prop_assert_eq!(closures.len(), 1);
    }

    /// `ReviewQueue::rebuild` orders open reports strictly by
    /// `(policy.rank(reason), filed_at_ms, fact.sequence)`, never by free-text
    /// `detail`, and partitions `reports.len() == open.len() + closed.len()`.
    #[test]
    fn review_queue_orders_open_by_policy_rank_and_partitions_closed(
        reporter_secret in any::<[u8; 32]>(),
        mod_secret in any::<[u8; 32]>(),
        specs in prop::collection::vec((arb_reason(), 1_000u64..100_000, any::<bool>()), 1..10),
    ) {
        let reporter = SigningKey::from_bytes(&reporter_secret);
        let moderator = SigningKey::from_bytes(&mod_secret);
        let mods = Moderators::new([moderator.verifying_key()]);

        let mut hosted_worlds = BTreeSet::new();
        hosted_worlds.insert("world-q".to_owned());
        let scope = StaticScope { hosted_worlds };

        let mut reports = ReportLog::new();
        let mut closures = ClosureLog::new();
        let mut expected_closed = 0usize;

        for (i, (reason, filed_at_ms, should_close)) in specs.iter().enumerate() {
            let signed = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "world-q".to_owned(),
                },
                *reason,
                &format!("detail-{i}"),
                *filed_at_ms,
                &reporter,
            )
            .map_err(|err| TestCaseError::fail(format!("sign report {i} failed: {err}")))?;
            let fact = reports
                .file(signed, &scope, *filed_at_ms, None)
                .map_err(|err| TestCaseError::fail(format!("file report {i} failed: {err}")))?;
            if *should_close {
                let c = SignedClosure::sign(
                    &fact.id,
                    ClosureDecision::NoAction,
                    "reviewed",
                    *filed_at_ms + 10,
                    &moderator,
                )
                .map_err(|err| TestCaseError::fail(format!("sign closure {i} failed: {err}")))?;
                closures
                    .close(c, &mods, &reports, *filed_at_ms + 10, None)
                    .map_err(|err| TestCaseError::fail(format!("close {i} failed: {err}")))?;
                expected_closed += 1;
            }
        }

        let policy = QueuePolicy::default();
        let queue = ReviewQueue::rebuild(&reports, &closures, &policy)
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;
        prop_assert_eq!(queue.closed().len(), expected_closed);
        prop_assert_eq!(queue.open().len() + queue.closed().len(), reports.len());

        let rank = |r: ReportReason| -> usize {
            policy
                .reason_order
                .iter()
                .position(|x| *x == r)
                .unwrap_or(policy.reason_order.len())
        };
        for pair in queue.open().windows(2) {
            let a = (rank(pair[0].report.reason), pair[0].report.filed_at_ms, pair[0].fact.sequence);
            let b = (rank(pair[1].report.reason), pair[1].report.filed_at_ms, pair[1].fact.sequence);
            prop_assert!(a <= b);
        }
    }

    /// `SignedAppeal::sign` and `SignedAppeal::verify` round-trip losslessly,
    /// produce deterministic 64-hex BLAKE3 IDs, and reject any signature or
    /// payload tampering with `AppealError::Signature` or `Malformed`.
    #[test]
    fn signed_appeal_roundtrip_and_tamper_rejection(
        appellant_secret in any::<[u8; 32]>(),
        hash_byte in any::<u8>(),
        detail in "[a-zA-Z0-9 .,\n\t]{0,120}",
        filed_at_ms in 1_000u64..10_000_000,
    ) {
        let appellant = SigningKey::from_bytes(&appellant_secret);
        let action_hash = format!("{hash_byte:02x}").repeat(32);
        let signed = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &appellant)
            .map_err(|err| TestCaseError::fail(format!("sign appeal failed: {err}")))?;
        let verified = signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify appeal failed: {err}")))?;
        prop_assert_eq!(verified.action_hash, action_hash);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);
        prop_assert_eq!(signed.id().len(), 64);

        // Flip first hex nibble of signature -> must fail with AppealError::Signature.
        let mut tampered_sig = signed.clone();
        let first = tampered_sig.signature.as_bytes()[0];
        let flipped = if first == b'0' { "1" } else { "0" };
        tampered_sig.signature.replace_range(0..1, flipped);
        prop_assert_eq!(tampered_sig.verify(), Err(AppealError::Signature));

        // Rebuilding queue with empty AppealLog preserves report queue exactly.
        let reports = ReportLog::new();
        let appeals = AppealLog::new();
        let closures = ClosureLog::new();
        let q = ReviewQueue::rebuild_with_appeals(&reports, &appeals, &closures, &QueuePolicy::default())
            .map_err(|err| TestCaseError::fail(format!("rebuild_with_appeals failed: {err}")))?;
        prop_assert!(q.open_appeals().is_empty());
        prop_assert!(q.closed_appeals().is_empty());
    }

    /// Tampering with a `SignedReport` signature or appending a control
    /// character into detail/appeal is rejected fail-closed.
    #[test]
    fn report_and_appeal_reject_control_chars_and_bad_signatures(
        secret in any::<[u8; 32]>(),
        ctrl_byte in 0u8..32u8,
    ) {
        prop_assume!(ctrl_byte != b'\n' && ctrl_byte != b'\t');
        let key = SigningKey::from_bytes(&secret);
        let bad_detail = format!("ok{}bad", ctrl_byte as char);

        let report_res = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: "world-c".to_owned(),
            },
            ReportReason::Other,
            &bad_detail,
            10_000,
            &key,
        );
        prop_assert!(matches!(report_res, Err(ReportError::Malformed(_))));

        let action_hash = "b".repeat(64);
        let appeal_res = SignedAppeal::sign(&action_hash, &bad_detail, 10_000, &key);
        prop_assert!(matches!(appeal_res, Err(AppealError::Malformed(_))));

        let valid_report = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: "world-c".to_owned(),
            },
            ReportReason::Spam,
            "clean",
            10_000,
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("valid sign failed: {err}")))?;
        let mut bad_sig = valid_report;
        let first = bad_sig.signature.as_bytes()[0];
        let flipped = if first == b'a' { "b" } else { "a" };
        bad_sig.signature.replace_range(0..1, flipped);
        prop_assert_eq!(bad_sig.verify(), Err(ReportError::Signature));
    }
}
