//! Cross-module property-based tests for `safety_appeal`, `safety_report`,
//! and `safety_review_queue` (`id-worlds` audit run `20261224-013932`).

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{AppealError, MAX_APPEAL_DETAIL_BYTES, SignedAppeal};
use id_worlds::safety_report::{
    HostedScope, MAX_DETAIL_BYTES, MAX_FUTURE_SKEW_MS, ReportError, ReportLog, ReportReason,
    ReportTarget, SignedReport,
};
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, MAX_CLOSURE_NOTE_BYTES, Moderators, QueueError, QueuePolicy,
    ReviewQueue, SignedClosure,
};
use id_worlds::world::Records;
use proptest::prelude::*;

fn hex64(ch: char) -> String {
    std::iter::repeat_n(ch, 64).collect()
}

proptest! {
    /// `SignedAppeal::sign` -> `verify` round-trips fields, rejects tampered
    /// signatures, and rejects detail strings exceeding `MAX_APPEAL_DETAIL_BYTES`.
    #[test]
    fn safety_appeal_sign_verify_tamper_and_bounds(
        seed in any::<[u8; 32]>(),
        hex_ch in prop::sample::select(vec!['0', '5', 'a', 'f']),
        detail in "[a-zA-Z0-9 .,!?-]{1,64}",
        filed_at_ms in 1_000u64..10_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let action_hash = hex64(hex_ch);
        let Ok(signed) = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &key) else {
            return Err(TestCaseError::fail("valid appeal sign should succeed"));
        };
        let Ok(verified) = signed.verify() else {
            return Err(TestCaseError::fail("signed appeal should verify"));
        };
        prop_assert_eq!(verified.action_hash, action_hash);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        let mut tampered = signed.clone();
        tampered.signature = hex64('0') + &hex64('0');
        prop_assert!(matches!(tampered.verify(), Err(AppealError::Signature)));

        let too_long = "x".repeat(MAX_APPEAL_DETAIL_BYTES + 1);
        prop_assert!(matches!(
            SignedAppeal::sign(&hex64(hex_ch), &too_long, filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));
    }

    /// `SignedReport::sign` -> `verify` preserves reason, target, and detail,
    /// yields deterministic `id()`, and rejects tampering and oversize details.
    #[test]
    fn safety_report_sign_verify_tamper_and_bounds(
        seed in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9-]{2,16}",
        reason_idx in 0usize..4,
        detail in "[a-zA-Z0-9 .,-]{0,64}",
        filed_at_ms in 1_000u64..10_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let reason = match reason_idx {
            0 => ReportReason::Spam,
            1 => ReportReason::Abuse,
            2 => ReportReason::Impersonation,
            _ => ReportReason::Other,
        };
        let target = ReportTarget::HostedWorld { world_id: world_id.clone() };
        let Ok(signed) = SignedReport::sign(target.clone(), reason, &detail, filed_at_ms, &key) else {
            return Err(TestCaseError::fail("valid report sign should succeed"));
        };
        prop_assert_eq!(signed.id(), signed.id());
        let Ok(verified) = signed.verify() else {
            return Err(TestCaseError::fail("signed report should verify"));
        };
        prop_assert_eq!(verified.reason, reason);
        prop_assert_eq!(verified.target, target);
        prop_assert_eq!(verified.detail, detail);

        let mut tampered = signed.clone();
        tampered.signature = hex64('f') + &hex64('f');
        prop_assert!(matches!(tampered.verify(), Err(ReportError::Signature)));

        let too_long = "z".repeat(MAX_DETAIL_BYTES + 1);
        prop_assert!(matches!(
            SignedReport::sign(ReportTarget::HostedWorld { world_id }, reason, &too_long, filed_at_ms, &key),
            Err(ReportError::Malformed(_))
        ), "expected Err");
    }

    /// `ReportLog::file` enforces `HostedScope`, rejects future-skewed filings,
    /// and is idempotent on duplicate filings.
    #[test]
    fn safety_report_log_scope_future_skew_and_idempotency(
        seed in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9-]{2,14}",
        now_ms in 10_000_000u64..10_000_000_000,
        extra_skew in 1u64..60_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut scope = HostedScope::new();
        let records = Records::new();
        prop_assert!(scope.host(&world_id, &records).is_ok());

        let Ok(signed) = SignedReport::sign(
            ReportTarget::HostedWorld { world_id: world_id.clone() },
            ReportReason::Spam,
            "spam detail",
            now_ms,
            &key,
        ) else {
            return Err(TestCaseError::fail("report sign failed"));
        };
        let mut log = ReportLog::new();
        let Ok(f1) = log.file(signed.clone(), &scope, now_ms, None) else {
            return Err(TestCaseError::fail("first filing should succeed"));
        };
        let Ok(f2) = log.file(signed, &scope, now_ms + 1, None) else {
            return Err(TestCaseError::fail("duplicate filing should be idempotent"));
        };
        prop_assert_eq!(f1.sequence, f2.sequence);
        prop_assert_eq!(f1.id, f2.id);
        prop_assert_eq!(log.len(), 1);

        let future_ms = now_ms.saturating_add(MAX_FUTURE_SKEW_MS).saturating_add(extra_skew);
        let Ok(future_report) = SignedReport::sign(
            ReportTarget::HostedWorld { world_id },
            ReportReason::Abuse,
            "future",
            future_ms,
            &key,
        ) else {
            return Err(TestCaseError::fail("future report sign failed"));
        };
        prop_assert!(matches!(
            log.file(future_report, &scope, now_ms, None),
            Err(ReportError::FromTheFuture { .. })
        ), "expected Err");
    }

    /// `SignedClosure::sign` -> `verify` round-trips decision and note, and
    /// rejects tampered signatures and notes longer than `MAX_CLOSURE_NOTE_BYTES`.
    #[test]
    fn safety_review_queue_closure_sign_verify_and_bounds(
        seed in any::<[u8; 32]>(),
        hex_ch in prop::sample::select(vec!['1', '4', 'b', 'e']),
        dec_idx in 0usize..3,
        note in "[a-zA-Z0-9 .,-]{0,64}",
        decided_at_ms in 1_000u64..10_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let report_id = hex64(hex_ch);
        let decision = match dec_idx {
            0 => ClosureDecision::Actioned,
            1 => ClosureDecision::NoAction,
            _ => ClosureDecision::Duplicate,
        };
        let Ok(signed) = SignedClosure::sign(&report_id, decision, &note, decided_at_ms, &key) else {
            return Err(TestCaseError::fail("valid closure sign should succeed"));
        };
        let Ok(verified) = signed.verify() else {
            return Err(TestCaseError::fail("signed closure should verify"));
        };
        prop_assert_eq!(verified.report_id, report_id);
        prop_assert_eq!(verified.decision, decision);
        prop_assert_eq!(verified.note, note);

        let mut tampered = signed.clone();
        tampered.signature = hex64('0') + &hex64('0');
        prop_assert!(matches!(tampered.verify(), Err(QueueError::Signature)));

        let too_long = "n".repeat(MAX_CLOSURE_NOTE_BYTES + 1);
        prop_assert!(matches!(
            SignedClosure::sign(&hex64(hex_ch), decision, &too_long, decided_at_ms, &key),
            Err(QueueError::Malformed(_))
        ));
    }

    /// `ClosureLog::close` + `ReviewQueue::rebuild` enforces moderator authority,
    /// rejects double-closing, and partitions open vs closed queue items cleanly.
    #[test]
    fn safety_review_queue_close_authority_and_rebuild_partition(
        rep_seed in any::<[u8; 32]>(),
        mod_seed in any::<[u8; 32]>(),
        stranger_seed in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9-]{2,12}",
        now_ms in 10_000_000u64..10_000_000_000,
    ) {
        prop_assume!(mod_seed != stranger_seed);
        let rep_key = SigningKey::from_bytes(&rep_seed);
        let mod_key = SigningKey::from_bytes(&mod_seed);
        let stranger_key = SigningKey::from_bytes(&stranger_seed);

        let mut scope = HostedScope::new();
        prop_assert!(scope.host(&world_id, &Records::new()).is_ok());

        let Ok(signed_rep) = SignedReport::sign(
            ReportTarget::HostedWorld { world_id },
            ReportReason::Abuse,
            "check",
            now_ms,
            &rep_key,
        ) else {
            return Err(TestCaseError::fail("report sign failed"));
        };
        let mut reports = ReportLog::new();
        let Ok(fact) = reports.file(signed_rep, &scope, now_ms, None) else {
            return Err(TestCaseError::fail("report file failed"));
        };

        let mods = Moderators::new([mod_key.verifying_key()]);
        let mut closures = ClosureLog::new();

        let Ok(bad_close) = SignedClosure::sign(&fact.id, ClosureDecision::NoAction, "", now_ms, &stranger_key) else {
            return Err(TestCaseError::fail("stranger closure sign failed"));
        };
        prop_assert!(matches!(
            closures.close(bad_close, &mods, &reports, now_ms, None),
            Err(QueueError::NotModerator(_))
        ));

        let Ok(good_close) = SignedClosure::sign(&fact.id, ClosureDecision::Actioned, "handled", now_ms, &mod_key) else {
            return Err(TestCaseError::fail("moderator closure sign failed"));
        };
        prop_assert!(closures.close(good_close.clone(), &mods, &reports, now_ms, None).is_ok());
        prop_assert!(matches!(
            closures.close(good_close, &mods, &reports, now_ms, None),
            Err(QueueError::AlreadyClosed(_))
        ));

        let policy = QueuePolicy { reason_order: vec![ReportReason::Abuse, ReportReason::Spam] };
        let Ok(queue) = ReviewQueue::rebuild(&reports, &closures, &policy) else {
            return Err(TestCaseError::fail("queue rebuild should succeed"));
        };
        prop_assert!(queue.open().is_empty());
        prop_assert_eq!(queue.closed().len(), 1);
    }
}
