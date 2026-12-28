//! Property-based tests for `safety_review_queue` and `creator_org_views` (#20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::creator_announcements::{
    Announcement, AnnouncementLog, AnnouncementSubject, PublishedSubjects,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexStatus, ProgramEntry, RebuildReason, WorldEntry,
};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, UNTAGGED_GROUP, ViewRequest,
    ViewUnavailable, check_schema_version,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use id_worlds::safety_report::{HostedScope, ReportLog, ReportReason, ReportTarget, SignedReport};
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, MAX_CLOSURE_NOTE_BYTES, Moderators, QueueError, QueuePolicy,
    ReviewQueue, SignedClosure,
};
use id_worlds::world::Records;
use proptest::prelude::*;

const AUTHOR_HEX: &str = "aa11bb22cc33dd44ee55ff66aa11bb22cc33dd44ee55ff66aa11bb22cc33dd44";
const BASE_NOW_MS: u64 = 1_800_000_000_000;

struct AllPublished;

impl PublishedSubjects for AllPublished {
    fn is_published(&self, _subject: &AnnouncementSubject) -> bool {
        true
    }
}

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn decision_strategy() -> impl Strategy<Value = ClosureDecision> {
    prop::sample::select(vec![
        ClosureDecision::Actioned,
        ClosureDecision::NoAction,
        ClosureDecision::Duplicate,
    ])
}

fn reason_strategy() -> impl Strategy<Value = ReportReason> {
    prop::sample::select(vec![
        ReportReason::Abuse,
        ReportReason::Impersonation,
        ReportReason::Spam,
        ReportReason::Other,
    ])
}

fn grouping_strategy() -> impl Strategy<Value = Grouping> {
    prop::sample::select(vec![Grouping::World, Grouping::State, Grouping::Tag])
}

fn hosted_scope() -> HostedScope {
    let mut scope = HostedScope::new();
    scope
        .host("quiz-hall", &Records::new())
        .expect("host quiz-hall");
    scope
        .host("chat-den", &Records::new())
        .expect("host chat-den");
    scope
}

fn make_identity(name: &str, version: u64, salt: u64) -> ProgramIdentity {
    ProgramIdentity {
        author: AUTHOR_HEX.to_owned(),
        name: name.to_owned(),
        version,
        content_hash: format!("{:064x}", version.saturating_mul(97).saturating_add(salt)),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_signed_closure_roundtrip_and_tamper_rejection(
        report_id_byte in any::<u8>(),
        decision in decision_strategy(),
        note in "[ -~\n\t]{0,120}",
        decided_at_ms in any::<u64>(),
        mod_seed in 1u8..=200,
    ) {
        let report_id = format!("{:02x}", report_id_byte).repeat(32);
        let moderator = key_from_seed(mod_seed);

        let signed = SignedClosure::sign(&report_id, decision, &note, decided_at_ms, &moderator)
            .expect("valid closure signs");
        let verified = signed.verify().expect("valid closure verifies");

        prop_assert_eq!(&verified.report_id, &report_id);
        prop_assert_eq!(verified.decision, decision);
        prop_assert_eq!(&verified.note, &note);
        prop_assert_eq!(verified.decided_at_ms, decided_at_ms);

        // Tampered signature must fail with QueueError::Signature.
        let mut tampered = signed.clone();
        tampered.signature = "00".repeat(64);
        prop_assert_eq!(tampered.verify(), Err(QueueError::Signature));

        // Disallowed control character in note must fail with QueueError::Malformed.
        let bad_note = format!("{note}\x07");
        let err_ctrl = SignedClosure::sign(&report_id, decision, &bad_note, decided_at_ms, &moderator);
        prop_assert!(matches!(err_ctrl, Err(QueueError::Malformed(_))));

        // Oversized note must fail with QueueError::Malformed.
        let over_note = "a".repeat(MAX_CLOSURE_NOTE_BYTES + 1);
        let err_len = SignedClosure::sign(&report_id, decision, &over_note, decided_at_ms, &moderator);
        prop_assert!(matches!(err_len, Err(QueueError::Malformed(_))));
    }

    #[test]
    fn prop_review_queue_policy_ordering_and_closure_partitioning(
        mod_seed in 1u8..=100,
        stranger_seed in 101u8..=200,
        reports_spec in prop::collection::vec(
            (reason_strategy(), 1u64..=10_000, any::<bool>(), decision_strategy()),
            1..=8,
        ),
        policy_order in prop::collection::vec(reason_strategy(), 0..=4),
    ) {
        let moderator = key_from_seed(mod_seed);
        let stranger = key_from_seed(stranger_seed);
        let moderators = Moderators::new([moderator.verifying_key()]);
        let scope = hosted_scope();

        let mut report_log = ReportLog::new();
        let mut facts = Vec::new();
        for (idx, (reason, age, _, _)) in reports_spec.iter().enumerate() {
            let reporter = key_from_seed(u8::try_from(idx + 1).unwrap_or(1));
            let world_id = if idx % 2 == 0 { "quiz-hall" } else { "chat-den" };
            let signed = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: world_id.to_owned(),
                },
                *reason,
                "",
                BASE_NOW_MS.saturating_sub(*age),
                &reporter,
            )
            .expect("sign report");
            let fact = report_log
                .file(signed, &scope, BASE_NOW_MS, None)
                .expect("file report");
            facts.push(fact);
        }

        let mut closures = ClosureLog::new();
        let mut expected_closed_ids = Vec::new();
        for (idx, ((_, _, should_close, decision), fact)) in
            reports_spec.iter().zip(facts.iter()).enumerate()
        {
            if *should_close {
                let signed = SignedClosure::sign(
                    &fact.id,
                    *decision,
                    "reviewed",
                    BASE_NOW_MS.saturating_add(u64::try_from(idx).unwrap_or(0)),
                    &moderator,
                )
                .expect("sign closure");
                let closed_fact = closures
                    .close(signed.clone(), &moderators, &report_log, BASE_NOW_MS, None)
                    .expect("close report");
                prop_assert_eq!(closed_fact.sequence, u64::try_from(expected_closed_ids.len() + 1).unwrap_or(1));
                expected_closed_ids.push(fact.id.clone());

                // Double-close must be rejected without mutating log length.
                let len_before = closures.len();
                let dup_err = closures.close(signed, &moderators, &report_log, BASE_NOW_MS, None);
                prop_assert_eq!(dup_err, Err(QueueError::AlreadyClosed(fact.id.clone())));
                prop_assert_eq!(closures.len(), len_before);
            }
        }

        // Stranger closure and unknown-report closure must be rejected cleanly.
        let stranger_closure = SignedClosure::sign(
            &facts[0].id,
            ClosureDecision::NoAction,
            "",
            BASE_NOW_MS,
            &stranger,
        )
        .expect("stranger sign");
        prop_assert!(matches!(
            closures.close(stranger_closure, &moderators, &report_log, BASE_NOW_MS, None),
            Err(QueueError::NotModerator(_))
        ));

        let unknown_id = "ff".repeat(32);
        let unknown_closure = SignedClosure::sign(
            &unknown_id,
            ClosureDecision::Duplicate,
            "",
            BASE_NOW_MS,
            &moderator,
        )
        .expect("unknown sign");
        prop_assert_eq!(
            closures.close(unknown_closure, &moderators, &report_log, BASE_NOW_MS, None),
            Err(QueueError::UnknownReport(unknown_id))
        );

        let policy = QueuePolicy {
            reason_order: policy_order.clone(),
        };
        let queue_a = ReviewQueue::rebuild(&report_log, &closures, &policy).expect("rebuild a");
        let queue_b = ReviewQueue::rebuild(&report_log, &closures, &policy).expect("rebuild b");
        prop_assert_eq!(&queue_a, &queue_b);

        prop_assert_eq!(queue_a.open().len() + queue_a.closed().len(), report_log.facts().len());
        prop_assert_eq!(queue_a.closed().len(), expected_closed_ids.len());

        let rank_of = |r: ReportReason| -> usize {
            policy_order
                .iter()
                .position(|listed| *listed == r)
                .unwrap_or(policy_order.len())
        };
        for pair in queue_a.open().windows(2) {
            let ka = (rank_of(pair[0].report.reason), pair[0].report.filed_at_ms, pair[0].fact.sequence);
            let kb = (rank_of(pair[1].report.reason), pair[1].report.filed_at_ms, pair[1].fact.sequence);
            prop_assert!(ka <= kb);
            prop_assert!(pair[0].closure.is_none());
        }
        for (item, expected_id) in queue_a.closed().iter().zip(expected_closed_ids.iter()) {
            prop_assert_eq!(&item.fact.id, expected_id);
            prop_assert!(item.closure.is_some());
        }
    }

    #[test]
    fn prop_org_view_totals_grouping_and_schema_version(
        grouping in grouping_strategy(),
        now_ms in 1_700_000_000_000u64..=1_900_000_000_000,
        entries_spec in prop::collection::vec(
            (
                0usize..=2,
                any::<bool>(),
                any::<bool>(),
                any::<bool>(),
                prop::collection::btree_set(
                    prop::sample::select(vec!["games".to_owned(), "tools".to_owned(), "music".to_owned()]),
                    0..=2,
                ),
            ),
            0..=10,
        ),
        bad_schema_version in 2u64..=100,
    ) {
        let world_ids = ["alpha", "beta", "gamma"];
        let worlds: Vec<WorldEntry> = world_ids
            .iter()
            .map(|id| WorldEntry {
                world_id: (*id).to_owned(),
                journal_bytes: 128,
                journal_entries: 3,
                journal_version: 1,
                torn_tail: false,
                installs: 1,
                active_module: None,
                last_activity_ms: Some(now_ms.saturating_sub(1_000)),
            })
            .collect();

        let mut programs = Vec::new();
        for (idx, (w_idx, is_pub, installed, active, tags)) in entries_spec.iter().enumerate() {
            let state = if *is_pub {
                ProgramPublishState::Published
            } else {
                ProgramPublishState::Draft
            };
            let ver = u64::try_from(idx + 1).unwrap_or(1);
            programs.push(ProgramEntry {
                world_id: world_ids[*w_idx].to_owned(),
                program: make_identity("prog", ver, ver),
                state,
                description: Some(format!("prog {ver}")),
                tags: tags.iter().cloned().collect(),
                installed: *installed,
                active: *active && *installed,
            });
        }

        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: AUTHOR_HEX.to_owned(),
            built_at_ms: now_ms.saturating_sub(60_000),
            worlds,
            programs: programs.clone(),
        };
        let mut req = ViewRequest::new(now_ms);
        req.grouping = grouping;

        let view = OrganizationView::build(
            &index,
            &IndexStatus::Rebuilt(RebuildReason::Missing),
            None,
            &req,
        );

        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(view.totals.worlds, 3);
        prop_assert_eq!(view.totals.programs, u64::try_from(programs.len()).unwrap_or(0));
        prop_assert_eq!(view.totals.drafts + view.totals.published, view.totals.programs);
        prop_assert_eq!(&view.announcements, &Section::Unavailable(ViewUnavailable::ScheduleNotLoaded));

        let grouped_total: usize = view.groups.iter().map(|g| g.programs.len()).sum();
        match grouping {
            Grouping::World | Grouping::State => {
                prop_assert_eq!(grouped_total, programs.len());
            }
            Grouping::Tag => {
                let has_untagged = programs.iter().any(|p| p.tags.is_empty());
                if has_untagged {
                    prop_assert_eq!(
                        view.groups.last().map(|g| g.key.as_str()),
                        Some(UNTAGGED_GROUP)
                    );
                } else {
                    prop_assert!(view.groups.iter().all(|g| g.key != UNTAGGED_GROUP));
                }
            }
        }

        let json_str = view.to_json().expect("serialize view");
        let mut json_val: serde_json::Value = serde_json::from_str(&json_str).expect("parse view json");
        prop_assert_eq!(check_schema_version(&json_val), Ok(ORG_VIEW_SCHEMA_VERSION));
        prop_assert_eq!(json_val["announcements"]["value"].clone(), serde_json::Value::Null);
        prop_assert_eq!(json_val["announcements"]["reason"].clone(), "schedule_not_loaded");

        json_val["schema_version"] = serde_json::json!(bad_schema_version);
        prop_assert_eq!(check_schema_version(&json_val), Err(Some(bad_schema_version)));
        json_val.as_object_mut().expect("object").remove("schema_version");
        prop_assert_eq!(check_schema_version(&json_val), Err(None));

        let text = view.to_text();
        prop_assert!(text.contains(&AUTHOR_HEX[..12]));
    }

    #[test]
    fn prop_org_view_schedule_partitioning_and_recent_limit(
        offsets in prop::collection::vec((-300_000i64..=300_000i64, any::<bool>()), 1..=8),
        recent_limit in 0usize..=6,
    ) {
        let base_t0 = BASE_NOW_MS;
        let view_now = base_t0 + 400_000;
        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: AUTHOR_HEX.to_owned(),
            built_at_ms: base_t0,
            worlds: vec![WorldEntry {
                world_id: "quiz-hall".to_owned(),
                journal_bytes: 64,
                journal_entries: 1,
                journal_version: 1,
                torn_tail: false,
                installs: 0,
                active_module: None,
                last_activity_ms: None,
            }],
            programs: Vec::new(),
        };

        let mut log = AnnouncementLog::new();
        let mut expected_upcoming = 0usize;
        let mut expected_overdue = 0usize;
        let mut expected_finished = 0usize;

        for (idx, (delta_from_view_now, cancel_it)) in offsets.iter().enumerate() {
            let due_at = if *delta_from_view_now >= 0 {
                view_now.saturating_add(u64::try_from(*delta_from_view_now).unwrap_or(0))
            } else {
                view_now.saturating_sub(u64::try_from(delta_from_view_now.unsigned_abs()).unwrap_or(0))
            };
            // Ensure due_at is strictly after base_t0 so scheduling succeeds.
            let due_at = due_at.max(base_t0 + 1_000 + u64::try_from(idx).unwrap_or(0));
            let id = log
                .schedule(
                    AnnouncementSubject::World {
                        world_id: "quiz-hall".to_owned(),
                    },
                    &format!("notice {idx}"),
                    due_at,
                    &AllPublished,
                    base_t0,
                    None,
                )
                .expect("schedule announcement");
            if *cancel_it {
                log.cancel(&id, base_t0 + 500 + u64::try_from(idx).unwrap_or(0), None)
                    .expect("cancel announcement");
                expected_finished += 1;
            } else if due_at >= view_now {
                expected_upcoming += 1;
            } else {
                expected_overdue += 1;
            }
        }

        let mut req = ViewRequest::new(view_now);
        req.recent_limit = recent_limit;
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &req);
        let sched = view.announcements.value().expect("schedule section present");

        prop_assert_eq!(sched.upcoming.len(), expected_upcoming);
        prop_assert_eq!(sched.overdue.len(), expected_overdue);
        prop_assert!(sched.recent.len() <= recent_limit);
        prop_assert_eq!(
            sched.recent.len() + usize::try_from(sched.recent_omitted).unwrap_or(0),
            expected_finished
        );
        prop_assert_eq!(
            view.worlds[0].pending_announcements,
            u64::try_from(expected_upcoming + expected_overdue).unwrap_or(0)
        );
    }
}
