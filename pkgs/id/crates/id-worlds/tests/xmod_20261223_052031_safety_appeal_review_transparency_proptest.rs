//! Cross-module property-based integration tests spanning `safety_appeal`,
//! `safety_review_queue`, and `safety_transparency` (audit run `20261223-052031`).
//!
//! Exercises transparency journal replay, read authority, appeal signing and
//! standing/duplicate/future-skew checks, moderator closure authority, queue
//! transitions (`open_appeals` -> `closed_appeals`), privacy redaction of
//! appeal/closure free text from `TransparencyView`, and torn-tail / oversized
//! line handling.

use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{AppealError, AppealLog, AppealStanding, SignedAppeal};
use id_worlds::safety_report::ReportLog;
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, Moderators, QueueError, QueuePolicy, ReviewQueue, SignedClosure,
};
use id_worlds::safety_transparency::{
    ReadAuthority, TransparencyAction, TransparencyEntry, TransparencyError, ViewLimits,
    ViewRequest, replay, replay_with_appeals,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use proptest::prelude::*;

struct StaticReaders<'a>(&'a [&'a str]);

impl ReadAuthority for StaticReaders<'_> {
    fn may_read(&self, reader: &str) -> bool {
        self.0.contains(&reader)
    }
}

struct SingleAppellant(String);

impl AppealStanding for SingleAppellant {
    fn may_appeal(&self, appellant: &str, _entry: &TransparencyEntry) -> bool {
        self.0 == appellant
    }
}

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,14}"
}

fn arb_decision() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

fn encode_journal(entries: &[JournalEntry]) -> Result<Vec<u8>, TestCaseError> {
    let mut out = Vec::new();
    for entry in entries {
        let line = serde_json::to_vec(entry)
            .map_err(|err| TestCaseError::fail(format!("encode journal entry: {err}")))?;
        out.extend_from_slice(&line);
        out.push(b'\n');
    }
    Ok(out)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_transparency_replay_appeal_filing_and_queue_closure(
        world_id in arb_slug(),
        participant_id in 1_u64..10_000_u64,
        mod_participant in 1_u64..10_000_u64,
        appellant_seed in any::<[u8; 32]>(),
        bystander_seed in any::<[u8; 32]>(),
        moderator_seed in any::<[u8; 32]>(),
        outsider_seed in any::<[u8; 32]>(),
        decision in arb_decision(),
        detail_token in "[a-z]{8,16}",
        note_token in "[a-z]{8,16}",
    ) {
        prop_assume!(appellant_seed != bystander_seed);
        prop_assume!(moderator_seed != outsider_seed);

        let now_ms = 1_795_000_000_000_u64;
        let journal_bytes = encode_journal(&[
            JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
            JournalEntry::Revoked {
                participant_id,
                by: Some(mod_participant),
                revoked_at: Some(now_ms - 500),
            },
        ])?;

        let auth = StaticReaders(&["owner"]);
        let empty_closures = ClosureLog::new();

        // Unauthorized reader is refused before reading the journal.
        let unauth_req = ViewRequest {
            world_id: &world_id,
            reader: "guest",
            limits: ViewLimits::default(),
        };
        prop_assert!(matches!(
            replay(Cursor::new(&journal_bytes), &empty_closures, &unauth_req, &auth),
            Err(TransparencyError::NotAuthorized)
        ));

        let req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits::default(),
        };
        let view = replay(Cursor::new(&journal_bytes), &empty_closures, &req, &auth)
            .map_err(|err| TestCaseError::fail(format!("initial replay failed: {err}")))?;
        prop_assert!(!view.journal_torn_tail);
        prop_assert_eq!(view.world_actions.entries.len(), 1);
        let action_hash = view.world_actions.entries[0].action_hash().to_owned();

        let appellant_key = SigningKey::from_bytes(&appellant_seed);
        let bystander_key = SigningKey::from_bytes(&bystander_seed);
        let moderator_key = SigningKey::from_bytes(&moderator_seed);
        let outsider_key = SigningKey::from_bytes(&outsider_seed);

        let appeal_detail = format!("private-appeal-{detail_token}");
        let signed_appeal = SignedAppeal::sign(&action_hash, &appeal_detail, now_ms - 100, &appellant_key)
            .map_err(|err| TestCaseError::fail(format!("sign appeal: {err}")))?;
        let verified_appeal = signed_appeal
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify appeal: {err}")))?;
        prop_assert_eq!(&verified_appeal.action_hash, &action_hash);

        // Tampering with signature fails verification.
        let mut tampered = signed_appeal.clone();
        tampered.signature = "00".repeat(64);
        prop_assert_eq!(tampered.verify(), Err(AppealError::Signature));

        let standing = SingleAppellant(verified_appeal.appellant.clone());
        let mut appeals = AppealLog::new();
        let mut closures = ClosureLog::new();

        // Bystander without standing is refused.
        let bystander_appeal =
            SignedAppeal::sign(&action_hash, "no standing", now_ms - 50, &bystander_key)
                .map_err(|err| TestCaseError::fail(format!("sign bystander: {err}")))?;
        prop_assert!(matches!(
            appeals.file(bystander_appeal, &view, &standing, &closures, now_ms, None),
            Err(AppealError::NoStanding(_))
        ));

        // Far-future filing time is refused.
        let future_appeal = SignedAppeal::sign(
            &action_hash,
            "future",
            now_ms.saturating_add(10_000_000),
            &appellant_key,
        )
        .map_err(|err| TestCaseError::fail(format!("sign future: {err}")))?;
        prop_assert!(matches!(
            appeals.file(future_appeal, &view, &standing, &closures, now_ms, None),
            Err(AppealError::FromTheFuture { .. })
        ), "assertion failed");

        // Valid filing succeeds and enters open_appeals.
        let fact = appeals
            .file(signed_appeal, &view, &standing, &closures, now_ms, None)
            .map_err(|err| TestCaseError::fail(format!("file valid appeal: {err}")))?;
        prop_assert_eq!(appeals.len(), 1);

        // A second distinct appeal by the same appellant on the same open action is refused.
        let second_appeal = SignedAppeal::sign(
            &action_hash,
            "second distinct detail",
            now_ms - 10,
            &appellant_key,
        )
        .map_err(|err| TestCaseError::fail(format!("sign second appeal: {err}")))?;
        prop_assert!(matches!(
            appeals.file(second_appeal, &view, &standing, &closures, now_ms, None),
            Err(AppealError::AlreadyOpen(_))
        ));

        let reports = ReportLog::new();
        let policy = QueuePolicy::default();
        let queue_open = ReviewQueue::rebuild_with_appeals(&reports, &appeals, &closures, &policy)
            .map_err(|err| TestCaseError::fail(format!("rebuild open queue: {err}")))?;
        prop_assert_eq!(queue_open.open_appeals().len(), 1);
        prop_assert_eq!(queue_open.closed_appeals().len(), 0);

        // Non-moderator closure is refused.
        let moderators = Moderators::new([moderator_key.verifying_key()]);
        let outsider_closure =
            SignedClosure::sign(&fact.id, decision, "unauthorized", now_ms, &outsider_key)
                .map_err(|err| TestCaseError::fail(format!("sign outsider closure: {err}")))?;
        prop_assert!(matches!(
            closures.close(outsider_closure, &moderators, &appeals, now_ms, None),
            Err(QueueError::NotModerator(_))
        ));

        // Authorized moderator closure moves appeal to closed_appeals and transparency view.
        let mod_note = format!("private-note-{note_token}");
        let mod_closure =
            SignedClosure::sign(&fact.id, decision, &mod_note, now_ms, &moderator_key)
                .map_err(|err| TestCaseError::fail(format!("sign mod closure: {err}")))?;
        closures
            .close(mod_closure, &moderators, &appeals, now_ms, None)
            .map_err(|err| TestCaseError::fail(format!("close appeal: {err}")))?;

        let queue_closed =
            ReviewQueue::rebuild_with_appeals(&reports, &appeals, &closures, &policy)
                .map_err(|err| TestCaseError::fail(format!("rebuild closed queue: {err}")))?;
        prop_assert_eq!(queue_closed.open_appeals().len(), 0);
        prop_assert_eq!(queue_closed.closed_appeals().len(), 1);

        let final_view = replay_with_appeals(
            Cursor::new(&journal_bytes),
            &closures,
            &appeals,
            &req,
            &auth,
        )
        .map_err(|err| TestCaseError::fail(format!("replay_with_appeals: {err}")))?;
        prop_assert_eq!(final_view.appeal_decisions.entries.len(), 1);
        prop_assert!(matches!(
            &final_view.appeal_decisions.entries[0].action,
            TransparencyAction::AppealDecided {
                appeal_id,
                contested,
                decision: d,
                ..
            } if appeal_id == &fact.id && contested == &action_hash && *d == decision
        ), "assertion failed");

        // Private appeal detail and moderator note must never leak into TransparencyView JSON.
        let view_json = serde_json::to_string(&final_view)
            .map_err(|err| TestCaseError::fail(format!("serialize view: {err}")))?;
        prop_assert!(!view_json.contains(&appeal_detail));
        prop_assert!(!view_json.contains(&mod_note));
    }

    #[test]
    fn prop_transparency_torn_tail_and_oversized_line_refusal(
        world_id in arb_slug(),
        max_line_bytes in 96_usize..256_usize,
    ) {
        let mut bytes = encode_journal(&[JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        }])?;
        bytes.extend_from_slice(b"{\"partial_torn_tail\":true");

        let auth = StaticReaders(&["owner"]);
        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: &world_id,
            reader: "owner",
            limits: ViewLimits {
                max_entries: 64,
                max_line_bytes,
            },
        };
        let torn_view = replay(Cursor::new(&bytes), &closures, &req, &auth)
            .map_err(|err| TestCaseError::fail(format!("torn tail replay: {err}")))?;
        prop_assert!(torn_view.journal_torn_tail);

        // An oversized line must fail closed with TransparencyError::OversizedLine.
        let mut oversized = encode_journal(&[JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        }])?;
        oversized.extend(std::iter::repeat_n(b'x', max_line_bytes + 8));
        oversized.push(b'\n');
        prop_assert!(matches!(
            replay(Cursor::new(&oversized), &closures, &req, &auth),
            Err(TransparencyError::OversizedLine { line: 2 })
        ), "assertion failed");
    }
}
