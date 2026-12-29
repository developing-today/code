//! Cross-module property-based tests for `safety_appeal`, `safety_review_queue`,
//! and `safety_transparency` (#20785).

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    AppealError, AppealLog, AppealStanding, MAX_APPEAL_DETAIL_BYTES, SignedAppeal,
};
use id_worlds::safety_report::{
    HostedScope, MAX_FUTURE_SKEW_MS, ReportLog, ReportReason, ReportTarget, SignedReport,
};
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, Moderators, QueueError, QueuePolicy, ReviewQueue, SignedClosure,
};
use id_worlds::safety_transparency::{
    ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyEntry, TransparencyError, ViewLimits,
    ViewRequest, action_hash, replay, replay_with_appeals,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

struct StaticReader(&'static str);

impl ReadAuthority for StaticReader {
    fn may_read(&self, reader: &str) -> bool {
        reader == self.0
    }
}

struct BoolStanding(bool);

impl AppealStanding for BoolStanding {
    fn may_appeal(&self, _appellant: &str, _entry: &TransparencyEntry) -> bool {
        self.0
    }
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
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Spam),
        Just(ReportReason::Other),
    ]
}

fn arb_safe_text() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.,:;!?\\n\\t-]{0,120}"
}

fn build_journal_bytes(
    world_id: &str,
    revocations: &[(u64, Option<u64>, Option<u64>)],
) -> Result<Vec<u8>, TestCaseError> {
    let mut out = Vec::new();
    let header = JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: MAX_JOURNAL_VERSION,
    };
    let header_bytes = serde_json::to_vec(&header)
        .map_err(|e| TestCaseError::fail(format!("header serialize failed: {e}")))?;
    out.extend_from_slice(&header_bytes);
    out.push(b'\n');

    for &(participant_id, by, revoked_at) in revocations {
        let entry = JournalEntry::Revoked {
            participant_id,
            by,
            revoked_at,
        };
        let line = serde_json::to_vec(&entry)
            .map_err(|e| TestCaseError::fail(format!("entry serialize failed: {e}")))?;
        out.extend_from_slice(&line);
        out.push(b'\n');
    }
    Ok(out)
}

proptest! {
    #[test]
    fn signed_appeal_roundtrip_and_tamper_resistance(
        key_seed in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        detail in arb_safe_text(),
        filed_at_ms in 1_u64..10_000_000_000_u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let action_hash_hex = encode_hex(&hash_bytes);

        let signed = SignedAppeal::sign(&action_hash_hex, &detail, filed_at_ms, &key)
            .map_err(|e| TestCaseError::fail(format!("SignedAppeal::sign failed: {e}")))?;
        let verified = signed
            .verify()
            .map_err(|e| TestCaseError::fail(format!("SignedAppeal::verify failed: {e}")))?;

        prop_assert_eq!(verified.action_hash, action_hash_hex);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);
        prop_assert_eq!(verified.appellant, encode_hex(&key.verifying_key().to_bytes()));

        let id1 = signed.id();
        let id2 = signed.id();
        prop_assert_eq!(&id1, &id2);
        prop_assert_eq!(id1.len(), 64);

        let mut tampered_sig = signed.clone();
        tampered_sig.signature = "00".repeat(64);
        prop_assert!(matches!(tampered_sig.verify(), Err(AppealError::Signature)));

        let mut tampered_doc = signed;
        tampered_doc.appeal.push(' ');
        prop_assert!(matches!(
            tampered_doc.verify(),
            Err(AppealError::Signature | AppealError::Malformed(_))
        ));

        let too_long = "a".repeat(MAX_APPEAL_DETAIL_BYTES + 1);
        prop_assert!(matches!(
            SignedAppeal::sign(&encode_hex(&hash_bytes), &too_long, filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));

        prop_assert!(matches!(
            SignedAppeal::sign(&encode_hex(&hash_bytes), "bad\x07ctrl", filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));
    }

    #[test]
    fn appeal_log_enforces_standing_skew_idempotency_and_single_open(
        key_seed in any::<[u8; 32]>(),
        participant_id in 1_u64..10_000_u64,
        now_ms in 10_000_000_u64..100_000_000_u64,
        detail1 in "[a-z0-9 ]{1,40}",
        detail2 in "[a-z0-9 ]{1,40}",
    ) {
        prop_assume!(detail1 != detail2);

        let journal = build_journal_bytes("arena", &[(participant_id, None, Some(now_ms))])?;
        let closures = ClosureLog::new();
        let auth = StaticReader("owner");
        let req = ViewRequest {
            world_id: "arena",
            reader: "owner",
            limits: ViewLimits::default(),
        };
        let view = replay(journal.as_slice(), &closures, &req, &auth)
            .map_err(|e| TestCaseError::fail(format!("replay failed: {e}")))?;
        let Some(entry) = view.world_actions.entries.first() else {
            return Err(TestCaseError::fail("expected one world action entry"));
        };
        let target_hash = entry.action_hash().to_owned();
        let key = SigningKey::from_bytes(&key_seed);

        let mut log = AppealLog::new();

        // Future timestamp beyond MAX_FUTURE_SKEW_MS is refused.
        let future_ms = now_ms.saturating_add(MAX_FUTURE_SKEW_MS).saturating_add(1);
        let future_appeal = SignedAppeal::sign(&target_hash, &detail1, future_ms, &key)
            .map_err(|e| TestCaseError::fail(format!("sign failed: {e}")))?;
        prop_assert!(matches!(
            log.file(future_appeal, &view, &BoolStanding(true), &closures, now_ms, None),
            Err(AppealError::FromTheFuture { .. })
        ), "assertion failed");
        prop_assert!(log.is_empty());

        // Unknown action hash is refused.
        let unknown_hash = encode_hex(&[0xff_u8; 32]);
        if unknown_hash != target_hash {
            let unknown_appeal = SignedAppeal::sign(&unknown_hash, &detail1, now_ms, &key)
                .map_err(|e| TestCaseError::fail(format!("sign failed: {e}")))?;
            prop_assert!(matches!(
                log.file(unknown_appeal, &view, &BoolStanding(true), &closures, now_ms, None),
                Err(AppealError::UnknownAction(_))
            ));
            prop_assert!(log.is_empty());
        }

        // Lack of standing is refused.
        let valid_appeal = SignedAppeal::sign(&target_hash, &detail1, now_ms, &key)
            .map_err(|e| TestCaseError::fail(format!("sign failed: {e}")))?;
        prop_assert!(matches!(
            log.file(valid_appeal.clone(), &view, &BoolStanding(false), &closures, now_ms, None),
            Err(AppealError::NoStanding(_))
        ));
        prop_assert!(log.is_empty());

        // Valid filing succeeds with sequence 1, and re-filing the exact same signed appeal is idempotent.
        let fact1 = log
            .file(valid_appeal.clone(), &view, &BoolStanding(true), &closures, now_ms, None)
            .map_err(|e| TestCaseError::fail(format!("valid appeal file failed: {e}")))?;
        prop_assert_eq!(fact1.sequence, 1);
        prop_assert_eq!(log.len(), 1);

        let fact_dup = log
            .file(valid_appeal, &view, &BoolStanding(true), &closures, now_ms, None)
            .map_err(|e| TestCaseError::fail(format!("idempotent appeal re-file failed: {e}")))?;
        prop_assert_eq!(fact_dup, fact1);
        prop_assert_eq!(log.len(), 1);

        // Second distinct appeal by same appellant on the same open action is refused.
        let second_appeal = SignedAppeal::sign(&target_hash, &detail2, now_ms, &key)
            .map_err(|e| TestCaseError::fail(format!("second sign failed: {e}")))?;
        prop_assert!(matches!(
            log.file(second_appeal, &view, &BoolStanding(true), &closures, now_ms, None),
            Err(AppealError::AlreadyOpen(_))
        ));
        prop_assert_eq!(log.len(), 1);
    }

    #[test]
    fn closure_log_enforces_moderator_authority_and_single_closure(
        mod_seed in any::<[u8; 32]>(),
        stranger_seed in any::<[u8; 32]>(),
        reporter_seed in any::<[u8; 32]>(),
        decision in arb_decision(),
        note in arb_safe_text(),
        now_ms in 1_000_000_u64..100_000_000_u64,
    ) {
        prop_assume!(mod_seed != stranger_seed);

        let mod_key = SigningKey::from_bytes(&mod_seed);
        let stranger_key = SigningKey::from_bytes(&stranger_seed);
        let reporter_key = SigningKey::from_bytes(&reporter_seed);

        let mut scope = HostedScope::new();
        scope
            .host("arena", &Records::new())
            .map_err(|e| TestCaseError::fail(format!("host failed: {e}")))?;

        let signed_report = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: "arena".to_owned(),
            },
            ReportReason::Spam,
            "spam detail",
            now_ms,
            &reporter_key,
        )
        .map_err(|e| TestCaseError::fail(format!("SignedReport::sign failed: {e}")))?;

        let mut reports = ReportLog::new();
        let report_fact = reports
            .file(signed_report, &scope, now_ms, None)
            .map_err(|e| TestCaseError::fail(format!("ReportLog::file failed: {e}")))?;

        let mods = Moderators::new([mod_key.verifying_key()]);
        let mut closures = ClosureLog::new();

        // Non-moderator is refused.
        let bad_sig = SignedClosure::sign(&report_fact.id, decision, &note, now_ms, &stranger_key)
            .map_err(|e| TestCaseError::fail(format!("sign failed: {e}")))?;
        prop_assert!(matches!(
            closures.close(bad_sig, &mods, &reports, now_ms, None),
            Err(QueueError::NotModerator(_))
        ));
        prop_assert!(closures.is_empty());

        // Unknown report id is refused.
        let unknown_id = encode_hex(&[0xaa_u8; 32]);
        if unknown_id != report_fact.id {
            let unknown_sig = SignedClosure::sign(&unknown_id, decision, &note, now_ms, &mod_key)
                .map_err(|e| TestCaseError::fail(format!("sign failed: {e}")))?;
            prop_assert!(matches!(
                closures.close(unknown_sig, &mods, &reports, now_ms, None),
                Err(QueueError::UnknownReport(_))
            ));
            prop_assert!(closures.is_empty());
        }

        // Valid moderator closes once; second close is refused.
        let good_sig = SignedClosure::sign(&report_fact.id, decision, &note, now_ms, &mod_key)
            .map_err(|e| TestCaseError::fail(format!("sign failed: {e}")))?;
        let fact = closures
            .close(good_sig.clone(), &mods, &reports, now_ms, None)
            .map_err(|e| TestCaseError::fail(format!("close failed: {e}")))?;
        prop_assert_eq!(fact.sequence, 1);
        prop_assert_eq!(closures.len(), 1);
        prop_assert!(closures.closure_of(&report_fact.id).is_some());

        prop_assert!(matches!(
            closures.close(good_sig, &mods, &reports, now_ms, None),
            Err(QueueError::AlreadyClosed(_))
        ));
        prop_assert_eq!(closures.len(), 1);
    }

    #[test]
    fn review_queue_rebuild_partitions_and_orders_by_policy(
        items in prop::collection::vec((arb_reason(), 1_000_u64..100_000_u64, any::<bool>()), 1..10),
        policy_order in prop::sample::subsequence(
            vec![ReportReason::Abuse, ReportReason::Impersonation, ReportReason::Spam, ReportReason::Other],
            0..=4,
        ),
    ) {
        let reporter_key = SigningKey::from_bytes(&[7_u8; 32]);
        let mod_key = SigningKey::from_bytes(&[9_u8; 32]);
        let mods = Moderators::new([mod_key.verifying_key()]);

        let mut scope = HostedScope::new();
        scope
            .host("arena", &Records::new())
            .map_err(|e| TestCaseError::fail(format!("host failed: {e}")))?;

        let mut reports = ReportLog::new();
        let mut closures = ClosureLog::new();
        let now_ms = 200_000_u64;

        for (idx, (reason, filed_at_ms, should_close)) in items.into_iter().enumerate() {
            let signed = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "arena".to_owned(),
                },
                reason,
                &format!("item-{idx}"),
                filed_at_ms,
                &reporter_key,
            )
            .map_err(|e| TestCaseError::fail(format!("sign report failed: {e}")))?;
            let fact = reports
                .file(signed, &scope, now_ms, None)
                .map_err(|e| TestCaseError::fail(format!("file report failed: {e}")))?;
            if should_close {
                let close = SignedClosure::sign(&fact.id, ClosureDecision::NoAction, "", now_ms, &mod_key)
                    .map_err(|e| TestCaseError::fail(format!("sign closure failed: {e}")))?;
                closures
                    .close(close, &mods, &reports, now_ms, None)
                    .map_err(|e| TestCaseError::fail(format!("close failed: {e}")))?;
            }
        }

        let policy = QueuePolicy {
            reason_order: policy_order.clone(),
        };
        let appeals = AppealLog::new();
        let q1 = ReviewQueue::rebuild_with_appeals(&reports, &appeals, &closures, &policy)
            .map_err(|e| TestCaseError::fail(format!("rebuild failed: {e}")))?;
        let q2 = ReviewQueue::rebuild_with_appeals(&reports, &appeals, &closures, &policy)
            .map_err(|e| TestCaseError::fail(format!("second rebuild failed: {e}")))?;
        prop_assert_eq!(&q1, &q2);

        prop_assert_eq!(q1.open().len() + q1.closed().len(), reports.len());
        prop_assert_eq!(q1.closed().len(), closures.len());

        let rank_of = |r: ReportReason| -> usize {
            policy_order
                .iter()
                .position(|&x| x == r)
                .unwrap_or(policy_order.len())
        };
        for pair in q1.open().windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            let key_a = (rank_of(a.report.reason), a.report.filed_at_ms, a.fact.sequence);
            let key_b = (rank_of(b.report.reason), b.report.filed_at_ms, b.fact.sequence);
            prop_assert!(key_a <= key_b);
            prop_assert!(a.closure.is_none());
        }
        for item in q1.closed() {
            prop_assert!(item.closure.is_some());
        }
    }

    #[test]
    fn transparency_replay_bounds_truncation_and_action_hash_stability(
        revocations in prop::collection::vec((1_u64..1000_u64, proptest::option::of(1_u64..50_u64), proptest::option::of(1_u64..1_000_000_u64)), 0..12),
        max_entries in 0_usize..=8_usize,
    ) {
        let journal = build_journal_bytes("arena", &revocations)?;
        let closures = ClosureLog::new();
        let appeals = AppealLog::new();
        let auth = StaticReader("owner");

        let denied = ViewRequest {
            world_id: "arena",
            reader: "stranger",
            limits: ViewLimits {
                max_entries,
                max_line_bytes: 64 * 1024,
            },
        };
        prop_assert!(matches!(
            replay_with_appeals(journal.as_slice(), &closures, &appeals, &denied, &auth),
            Err(TransparencyError::NotAuthorized)
        ));

        let req = ViewRequest {
            world_id: "arena",
            reader: "owner",
            limits: ViewLimits {
                max_entries,
                max_line_bytes: 64 * 1024,
            },
        };
        let v1 = replay_with_appeals(journal.as_slice(), &closures, &appeals, &req, &auth)
            .map_err(|e| TestCaseError::fail(format!("replay_with_appeals failed: {e}")))?;
        let v2 = replay_with_appeals(journal.as_slice(), &closures, &appeals, &req, &auth)
            .map_err(|e| TestCaseError::fail(format!("second replay failed: {e}")))?;
        prop_assert_eq!(&v1, &v2);

        prop_assert_eq!(v1.schema_version, TRANSPARENCY_SCHEMA_VERSION);
        prop_assert!(!v1.journal_torn_tail);
        let expected_total = u64::try_from(revocations.len())
            .map_err(|e| TestCaseError::fail(format!("len conversion failed: {e}")))?;
        prop_assert_eq!(v1.world_actions.total, expected_total);
        prop_assert_eq!(v1.world_actions.entries.len(), revocations.len().min(max_entries));
        prop_assert_eq!(v1.world_actions.truncated, revocations.len() > max_entries);

        for entry in &v1.world_actions.entries {
            let recomputed = action_hash(&entry.action);
            prop_assert_eq!(entry.action_hash(), recomputed.as_str());
            prop_assert_eq!(recomputed.len(), 64);
            prop_assert!(v1.find(entry.action_hash()).is_some());
        }
    }
}
