//! Cross-module property tests for `safety_appeal`, `safety_report`,
//! and `safety_review_queue` (`id-worlds` audit batch `20261224-063539`).

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    APPEAL_DOMAIN, AppealError, AppealLog, AppealStanding, MAX_APPEAL_DETAIL_BYTES, SignedAppeal,
};
use id_worlds::safety_report::{
    HostedScope, MAX_DETAIL_BYTES, MAX_FUTURE_SKEW_MS, ReportError, ReportLog, ReportReason,
    ReportTarget, SignedReport,
};
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, Moderators, QueueError, QueuePolicy, ReviewQueue, SignedClosure,
};
use id_worlds::safety_transparency::{
    ReadAuthority, TransparencyEntry, ViewLimits, ViewRequest, replay_with_appeals,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;
use tempfile::TempDir;

struct AllowAllReaders;
impl ReadAuthority for AllowAllReaders {
    fn may_read(&self, _reader: &str) -> bool {
        true
    }
}

struct ExactAppellant {
    allowed: String,
}

impl AppealStanding for ExactAppellant {
    fn may_appeal(&self, appellant: &str, _entry: &TransparencyEntry) -> bool {
        appellant == self.allowed
    }
}

fn reason_strategy() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Spam),
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Other),
    ]
}

fn decision_strategy() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,20}"
}

fn detail_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,_-]{0,64}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_report_closure_appeal_and_queue_rebuild_lifecycle(
        reporter_seed in any::<[u8; 32]>(),
        mod_seed in any::<[u8; 32]>(),
        appellant_seed in any::<[u8; 32]>(),
        world_id in world_id_strategy(),
        reason in reason_strategy(),
        decision in decision_strategy(),
        report_detail in detail_strategy(),
        closure_note in detail_strategy(),
        appeal_detail in "[a-zA-Z0-9 .,_-]{1,64}",
        now_ms in 1_700_000_000_000u64..1_800_000_000_000u64,
    ) {
        let reporter = SigningKey::from_bytes(&reporter_seed);
        let moderator = SigningKey::from_bytes(&mod_seed);
        let appellant = SigningKey::from_bytes(&appellant_seed);

        let mut scope = HostedScope::new();
        scope
            .host(&world_id, &Records::new())
            .map_err(|err| TestCaseError::fail(format!("host world failed: {err}")))?;

        let signed_report = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: world_id.clone(),
            },
            reason,
            &report_detail,
            now_ms,
            &reporter,
        )
        .map_err(|err| TestCaseError::fail(format!("sign report failed: {err}")))?;

        let mut reports = ReportLog::new();
        let report_fact = reports
            .file(signed_report.clone(), &scope, now_ms, None)
            .map_err(|err| TestCaseError::fail(format!("file report failed: {err}")))?;
        prop_assert_eq!(reports.len(), 1);

        // Idempotent re-filing returns the identical fact.
        let dup_fact = reports
            .file(signed_report, &scope, now_ms, None)
            .map_err(|err| TestCaseError::fail(format!("re-file report failed: {err}")))?;
        prop_assert_eq!(dup_fact.id, report_fact.id.clone());
        prop_assert_eq!(reports.len(), 1);

        let mut closures = ClosureLog::new();
        let mut appeals = AppealLog::new();
        let policy = QueuePolicy::default();

        let q_open = ReviewQueue::rebuild_with_appeals(&reports, &appeals, &closures, &policy)
            .map_err(|err| TestCaseError::fail(format!("rebuild open failed: {err}")))?;
        prop_assert_eq!(q_open.open().len(), 1);
        prop_assert!(q_open.closed().is_empty());

        let mods = Moderators::new([moderator.verifying_key()]);
        let signed_closure = SignedClosure::sign(
            &report_fact.id,
            decision,
            &closure_note,
            now_ms,
            &moderator,
        )
        .map_err(|err| TestCaseError::fail(format!("sign closure failed: {err}")))?;
        let _closed_fact = closures
            .close(signed_closure, &mods, &reports, now_ms, None)
            .map_err(|err| TestCaseError::fail(format!("close report failed: {err}")))?;

        let mut journal_bytes = serde_json::to_vec(&JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        })
        .map_err(|err| TestCaseError::fail(format!("journal header failed: {err}")))?;
        journal_bytes.push(b'\n');
        let view = replay_with_appeals(
            journal_bytes.as_slice(),
            &closures,
            &appeals,
            &ViewRequest {
                world_id: &world_id,
                reader: "owner",
                limits: ViewLimits::default(),
            },
            &AllowAllReaders,
        )
        .map_err(|err| TestCaseError::fail(format!("replay_with_appeals failed: {err}")))?;
        let entry = view
            .report_closures
            .entries
            .first()
            .ok_or_else(|| TestCaseError::fail("expected closure entry in transparency view"))?;
        let action_hash = entry.action_hash().to_owned();

        let signed_appeal = SignedAppeal::sign(&action_hash, &appeal_detail, now_ms, &appellant)
            .map_err(|err| TestCaseError::fail(format!("sign appeal failed: {err}")))?;
        let verified_appeal = signed_appeal
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify appeal failed: {err}")))?;
        let standing = ExactAppellant {
            allowed: verified_appeal.appellant,
        };
        let appeal_fact = appeals
            .file(signed_appeal, &view, &standing, &closures, now_ms, None)
            .map_err(|err| TestCaseError::fail(format!("file appeal failed: {err}")))?;

        let q_with_appeal =
            ReviewQueue::rebuild_with_appeals(&reports, &appeals, &closures, &policy)
                .map_err(|err| TestCaseError::fail(format!("rebuild with appeal failed: {err}")))?;
        prop_assert!(q_with_appeal.open().is_empty());
        prop_assert_eq!(q_with_appeal.closed().len(), 1);
        prop_assert_eq!(q_with_appeal.open_appeals().len(), 1);
        prop_assert!(q_with_appeal.closed_appeals().is_empty());

        let appeal_closure = SignedClosure::sign(
            &appeal_fact.id,
            ClosureDecision::NoAction,
            "reviewed",
            now_ms + 1,
            &moderator,
        )
        .map_err(|err| TestCaseError::fail(format!("sign appeal closure failed: {err}")))?;
        let _closed_appeal = closures
            .close(appeal_closure, &mods, &(&reports, &appeals), now_ms + 1, None)
            .map_err(|err| TestCaseError::fail(format!("close appeal failed: {err}")))?;

        let q_final = ReviewQueue::rebuild_with_appeals(&reports, &appeals, &closures, &policy)
            .map_err(|err| TestCaseError::fail(format!("rebuild final failed: {err}")))?;
        prop_assert!(q_final.open_appeals().is_empty());
        prop_assert_eq!(q_final.closed_appeals().len(), 1);
        prop_assert!(!APPEAL_DOMAIN.is_empty());
    }

    #[test]
    fn prop_report_intake_rejects_unhosted_world_and_future_skew(
        reporter_seed in any::<[u8; 32]>(),
        hosted_world in world_id_strategy(),
        unhosted_world in world_id_strategy(),
        reason in reason_strategy(),
        now_ms in 1_700_000_000_000u64..1_800_000_000_000u64,
        extra_skew in 1u64..60_000u64,
    ) {
        prop_assume!(hosted_world != unhosted_world);
        let reporter = SigningKey::from_bytes(&reporter_seed);
        let mut scope = HostedScope::new();
        scope
            .host(&hosted_world, &Records::new())
            .map_err(|err| TestCaseError::fail(format!("host failed: {err}")))?;

        let out_of_scope = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: unhosted_world,
            },
            reason,
            "out of scope",
            now_ms,
            &reporter,
        )
        .map_err(|err| TestCaseError::fail(format!("sign out of scope failed: {err}")))?;
        let mut reports = ReportLog::new();
        prop_assert!(reports.file(out_of_scope, &scope, now_ms, None).is_err());
        prop_assert!(reports.is_empty());

        let too_future = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: hosted_world,
            },
            reason,
            "future",
            now_ms + MAX_FUTURE_SKEW_MS + extra_skew,
            &reporter,
        )
        .map_err(|err| TestCaseError::fail(format!("sign future failed: {err}")))?;
        let res = reports.file(too_future, &scope, now_ms, None);
        prop_assert!(matches!(res, Err(ReportError::FromTheFuture { .. })), "expected Err");
        prop_assert!(reports.is_empty());
    }

    #[test]
    fn prop_non_moderator_and_duplicate_closure_rejected(
        reporter_seed in any::<[u8; 32]>(),
        mod_seed in any::<[u8; 32]>(),
        stranger_seed in any::<[u8; 32]>(),
        world_id in world_id_strategy(),
        now_ms in 1_700_000_000_000u64..1_800_000_000_000u64,
    ) {
        prop_assume!(mod_seed != stranger_seed);
        let reporter = SigningKey::from_bytes(&reporter_seed);
        let moderator = SigningKey::from_bytes(&mod_seed);
        let stranger = SigningKey::from_bytes(&stranger_seed);

        let mut scope = HostedScope::new();
        scope
            .host(&world_id, &Records::new())
            .map_err(|err| TestCaseError::fail(format!("host failed: {err}")))?;
        let signed = SignedReport::sign(
            ReportTarget::HostedWorld { world_id },
            ReportReason::Abuse,
            "abuse report",
            now_ms,
            &reporter,
        )
        .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        let mut reports = ReportLog::new();
        let fact = reports
            .file(signed, &scope, now_ms, None)
            .map_err(|err| TestCaseError::fail(format!("file failed: {err}")))?;

        let mods = Moderators::new([moderator.verifying_key()]);
        let mut closures = ClosureLog::new();

        let bad_closure = SignedClosure::sign(
            &fact.id,
            ClosureDecision::Actioned,
            "unauthorized",
            now_ms,
            &stranger,
        )
        .map_err(|err| TestCaseError::fail(format!("sign stranger failed: {err}")))?;
        prop_assert!(matches!(
            closures.close(bad_closure, &mods, &reports, now_ms, None),
            Err(QueueError::NotModerator(_))
        ));

        let good_closure = SignedClosure::sign(
            &fact.id,
            ClosureDecision::Actioned,
            "valid",
            now_ms,
            &moderator,
        )
        .map_err(|err| TestCaseError::fail(format!("sign good failed: {err}")))?;
        let _ = closures
            .close(good_closure.clone(), &mods, &reports, now_ms, None)
            .map_err(|err| TestCaseError::fail(format!("close good failed: {err}")))?;
        prop_assert!(matches!(
            closures.close(good_closure, &mods, &reports, now_ms + 1, None),
            Err(QueueError::AlreadyClosed(_))
        ));
    }

    #[test]
    fn prop_queue_policy_orders_open_reports_by_configured_reason_priority(
        reporter_seed in any::<[u8; 32]>(),
        world_id in world_id_strategy(),
        now_ms in 1_700_000_000_000u64..1_800_000_000_000u64,
    ) {
        let reporter = SigningKey::from_bytes(&reporter_seed);
        let mut scope = HostedScope::new();
        scope
            .host(&world_id, &Records::new())
            .map_err(|err| TestCaseError::fail(format!("host failed: {err}")))?;

        let mut reports = ReportLog::new();
        for (offset, reason) in [
            ReportReason::Other,
            ReportReason::Spam,
            ReportReason::Impersonation,
            ReportReason::Abuse,
        ]
        .into_iter()
        .enumerate()
        {
            let ts = now_ms + u64::try_from(offset).unwrap_or(0);
            let signed = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: world_id.clone(),
                },
                reason,
                "priority check",
                ts,
                &reporter,
            )
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
            let _ = reports
                .file(signed, &scope, ts, None)
                .map_err(|err| TestCaseError::fail(format!("file failed: {err}")))?;
        }

        let closures = ClosureLog::new();
        let queue = ReviewQueue::rebuild(&reports, &closures, &QueuePolicy::default())
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;
        let ordered: Vec<ReportReason> = queue.open().iter().map(|item| item.report.reason).collect();
        prop_assert_eq!(
            ordered,
            vec![
                ReportReason::Abuse,
                ReportReason::Impersonation,
                ReportReason::Spam,
                ReportReason::Other,
            ]
        );
    }

    #[test]
    fn prop_disk_persistence_roundtrip_and_detail_bounds(
        reporter_seed in any::<[u8; 32]>(),
        mod_seed in any::<[u8; 32]>(),
        world_id in world_id_strategy(),
        now_ms in 1_700_000_000_000u64..1_800_000_000_000u64,
    ) {
        let reporter = SigningKey::from_bytes(&reporter_seed);
        let moderator = SigningKey::from_bytes(&mod_seed);

        let oversize_report = "x".repeat(MAX_DETAIL_BYTES + 1);
        prop_assert!(SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: world_id.clone(),
            },
            ReportReason::Spam,
            &oversize_report,
            now_ms,
            &reporter,
        )
        .is_err(), "expected match");

        let oversize_appeal = "y".repeat(MAX_APPEAL_DETAIL_BYTES + 1);
        prop_assert!(matches!(
            SignedAppeal::sign(&"a".repeat(64), &oversize_appeal, now_ms, &reporter),
            Err(AppealError::Malformed(_))
        ));

        let dir = TempDir::new().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let mut scope = HostedScope::new();
        scope
            .host(&world_id, &Records::new())
            .map_err(|err| TestCaseError::fail(format!("host failed: {err}")))?;

        let mut reports = ReportLog::new();
        let signed = SignedReport::sign(
            ReportTarget::HostedWorld { world_id },
            ReportReason::Impersonation,
            "persisted",
            now_ms,
            &reporter,
        )
        .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        let fact = reports
            .file(signed, &scope, now_ms, Some(dir.path()))
            .map_err(|err| TestCaseError::fail(format!("file to disk failed: {err}")))?;

        let mut closures = ClosureLog::new();
        let mods = Moderators::new([moderator.verifying_key()]);
        let closure = SignedClosure::sign(
            &fact.id,
            ClosureDecision::Actioned,
            "persisted close",
            now_ms,
            &moderator,
        )
        .map_err(|err| TestCaseError::fail(format!("sign closure failed: {err}")))?;
        let _ = closures
            .close(closure, &mods, &reports, now_ms, Some(dir.path()))
            .map_err(|err| TestCaseError::fail(format!("close to disk failed: {err}")))?;

        let reloaded_reports = ReportLog::load(dir.path())
            .map_err(|err| TestCaseError::fail(format!("reload reports failed: {err}")))?;
        let reloaded_closures = ClosureLog::load(dir.path())
            .map_err(|err| TestCaseError::fail(format!("reload closures failed: {err}")))?;
        let reloaded_appeals = AppealLog::load(dir.path())
            .map_err(|err| TestCaseError::fail(format!("reload appeals failed: {err}")))?;
        prop_assert_eq!(reloaded_reports.len(), 1);
        prop_assert_eq!(reloaded_closures.len(), 1);
        prop_assert!(reloaded_appeals.is_empty());
    }
}
