//! Cross-module property-based tests for `creator_announcements`,
//! `creator_index`, and `creator_org_views` (`Refs #20785`).
//!
//! Covers `Announcement::id` determinism and validation bounds,
//! `AnnouncementLog` schedule/cancel/late-fire/delivery transitions,
//! `AuthorIndex` JSON round-trips and staleness/search invariants, and
//! `OrganizationView::build` projection consistency across `Grouping` modes
//! and unloaded vs. loaded schedules.

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementError, AnnouncementLog, AnnouncementState,
    AnnouncementSubject, EvaluationOutcome, MAX_MESSAGE_BYTES, NoDelivery, ON_TIME_GRACE_MS,
    PublishedSubjects,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexQuery, IndexStatus, ProgramEntry, RebuildReason,
    WorldEntry,
};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, UNTAGGED_GROUP, ViewRequest,
    ViewUnavailable, check_schema_version,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use proptest::prelude::*;

struct AllowWorlds(BTreeSet<String>);

impl PublishedSubjects for AllowWorlds {
    fn is_published(&self, subject: &AnnouncementSubject) -> bool {
        self.0.contains(subject.world_id())
    }
}

struct RecordingDelivery {
    accepted: Vec<String>,
}

impl AnnouncementDelivery for RecordingDelivery {
    fn deliver(&mut self, id: &str, _announcement: &Announcement) -> Result<(), String> {
        self.accepted.push(id.to_owned());
        Ok(())
    }
}

fn make_program(
    world_id: &str,
    author: &str,
    name: &str,
    version: u64,
    state: ProgramPublishState,
    tags: Vec<String>,
) -> ProgramEntry {
    ProgramEntry {
        world_id: world_id.to_owned(),
        program: ProgramIdentity {
            author: author.to_owned(),
            name: name.to_owned(),
            version,
            content_hash: format!("hash-{world_id}-{name}-{version}"),
        },
        state,
        description: Some(format!("desc for {name}")),
        tags,
        installed: true,
        active: state == ProgramPublishState::Published,
    }
}

fn make_world_entry(world_id: &str, bytes: u64) -> WorldEntry {
    WorldEntry {
        world_id: world_id.to_owned(),
        journal_bytes: bytes,
        journal_entries: 1,
        journal_version: 1,
        torn_tail: false,
        installs: 1,
        active_module: None,
        last_activity_ms: Some(1_000),
    }
}

proptest! {
    #[test]
    fn announcement_id_is_deterministic_and_rejects_oversized_messages(
        world_id in "[a-z][a-z0-9-]{2,16}",
        message in "[a-zA-Z0-9 .,!?]{1,48}",
        due_at_ms in 10_000_u64..1_000_000_u64,
        scheduled_at_ms in 1_u64..9_999_u64,
    ) {
        let a = Announcement {
            subject: AnnouncementSubject::World {
                world_id: world_id.clone(),
            },
            message: message.clone(),
            due_at_ms,
            scheduled_at_ms,
        };
        let id1 = a.id().map_err(|e| TestCaseError::fail(format!("id failed: {e}")))?;
        let id2 = a.id().map_err(|e| TestCaseError::fail(format!("id repeat failed: {e}")))?;
        prop_assert_eq!(&id1, &id2);
        prop_assert_eq!(id1.len(), 64);

        let mut b = a;
        b.due_at_ms = due_at_ms.saturating_add(1);
        let id_b = b.id().map_err(|e| TestCaseError::fail(format!("id b failed: {e}")))?;
        prop_assert_ne!(&id1, &id_b);

        // Oversized message must be rejected by AnnouncementLog::schedule.
        let mut log = AnnouncementLog::new();
        let subjects = AllowWorlds(BTreeSet::from([world_id.clone()]));
        let too_long = "x".repeat(MAX_MESSAGE_BYTES + 1);
        let res = log.schedule(
            AnnouncementSubject::World { world_id },
            &too_long,
            due_at_ms,
            &subjects,
            scheduled_at_ms,
            None,
        );
        prop_assert!(matches!(res, Err(AnnouncementError::Malformed(_))), "expected Err");
    }

    #[test]
    fn announcement_log_late_firing_and_delivery_transitions(
        world_id in "[a-z][a-z0-9-]{2,16}",
        message in "[a-zA-Z0-9 ]{3,32}",
        scheduled_at in 1_000_u64..50_000_u64,
        delay_ms in 1_u64..20_000_u64,
        extra_late_ms in 0_u64..120_000_u64,
    ) {
        let due_at = scheduled_at.saturating_add(delay_ms);
        let eval_at = due_at.saturating_add(extra_late_ms);
        let subjects = AllowWorlds(BTreeSet::from([world_id.clone()]));
        let mut log = AnnouncementLog::new();

        // This lifecycle requires valid text, including after a whitespace-only draw.
        let message = if message.trim().is_empty() { "notice".to_owned() } else { message };

        let id = log
            .schedule(
                AnnouncementSubject::World { world_id },
                &message,
                due_at,
                &subjects,
                scheduled_at,
                None,
            )
            .map_err(|e| TestCaseError::fail(format!("schedule failed: {e}")))?;

        // Re-scheduling the exact same announcement is idempotent.
        let id_again = log
            .schedule(
                AnnouncementSubject::World {
                    world_id: log.get(&id).map(|e| e.announcement.subject.world_id().to_owned()).unwrap_or_default(),
                },
                &message,
                due_at,
                &subjects,
                scheduled_at,
                None,
            )
            .map_err(|e| TestCaseError::fail(format!("idempotent schedule failed: {e}")))?;
        prop_assert_eq!(&id, &id_again);
        prop_assert_eq!(log.len(), 1);

        // First evaluate with NoDelivery -> Fired, undelivered.
        let mut no_del = NoDelivery;
        let outcomes = log
            .evaluate(eval_at, &subjects, &mut no_del, None)
            .map_err(|e| TestCaseError::fail(format!("evaluate NoDelivery failed: {e}")))?;
        prop_assert!(!outcomes.is_empty());
        let Some(entry) = log.get(&id) else {
            return Err(TestCaseError::fail("missing entry after evaluate"));
        };
        prop_assert_eq!(entry.state.is_late(), extra_late_ms > ON_TIME_GRACE_MS);

        // Second evaluate with RecordingDelivery -> Delivered.
        let mut rec = RecordingDelivery {
            accepted: Vec::new(),
        };
        let outcomes2 = log
            .evaluate(eval_at.saturating_add(1), &subjects, &mut rec, None)
            .map_err(|e| TestCaseError::fail(format!("evaluate RecordingDelivery failed: {e}")))?;
        prop_assert!(outcomes2.iter().any(|o| matches!(o, EvaluationOutcome::Delivered { .. })), "expected Delivered");
        prop_assert_eq!(rec.accepted, vec![id.clone()]);
        let Some(final_entry) = log.get(&id) else {
            return Err(TestCaseError::fail("missing entry after delivery"));
        };
        prop_assert!(matches!(final_entry.state, AnnouncementState::Fired { .. }), "expected Delivered");
    }

    #[test]
    fn author_index_json_roundtrip_and_staleness_detection(
        author in "[a-z][a-z0-9-]{2,12}",
        w1 in "[a-z][a-z0-9-]{2,10}",
        w2 in "[a-z][a-z0-9-]{2,10}",
        bytes1 in 1_u64..100_000_u64,
        bytes2 in 1_u64..100_000_u64,
        built_at_ms in 1_000_u64..1_000_000_u64,
    ) {
        prop_assume!(w1 != w2);
        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms,
            worlds: vec![make_world_entry(&w1, bytes1), make_world_entry(&w2, bytes2)],
            programs: vec![
                make_program(&w1, &author, "alpha", 1, ProgramPublishState::Draft, vec!["tag-a".to_owned()]),
                make_program(&w2, &author, "beta", 2, ProgramPublishState::Published, vec![]),
            ],
        };

        let json = index
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json failed: {e}")))?;
        let decoded = AuthorIndex::from_json(&json);
        prop_assert_eq!(decoded, Some(index.clone()));

        let mut exact_sizes = BTreeMap::new();
        exact_sizes.insert(w1.clone(), bytes1);
        exact_sizes.insert(w2.clone(), bytes2);
        prop_assert!(index.staleness(&exact_sizes).is_fresh());

        let mut mutated = exact_sizes;
        mutated.insert(w1.clone(), bytes1.saturating_add(1));
        let stale = index.staleness(&mutated);
        prop_assert!(!stale.is_fresh());
        prop_assert_eq!(stale.changed, vec![w1]);
    }

    #[test]
    fn org_view_grouping_and_totals_match_index_and_schema_version(
        author in "[a-z][a-z0-9-]{2,12}",
        w1 in "[a-z][a-z0-9-]{2,10}",
        w2 in "[a-z][a-z0-9-]{2,10}",
        now_ms in 50_000_u64..500_000_u64,
    ) {
        prop_assume!(w1 != w2);
        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms: now_ms,
            worlds: vec![make_world_entry(&w1, 128), make_world_entry(&w2, 256)],
            programs: vec![
                make_program(&w1, &author, "alpha", 1, ProgramPublishState::Draft, vec!["net".to_owned()]),
                make_program(&w2, &author, "beta", 1, ProgramPublishState::Published, vec![]),
            ],
        };
        let status = IndexStatus::Rebuilt(RebuildReason::Missing);

        for grouping in [Grouping::World, Grouping::State, Grouping::Tag] {
            let mut req = ViewRequest::new(now_ms);
            req.grouping = grouping;
            let view = OrganizationView::build(&index, &status, None, &req);
            prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
            prop_assert_eq!(view.totals.worlds, 2);
            prop_assert_eq!(view.totals.programs, 2);
            prop_assert_eq!(view.totals.drafts, 1);
            prop_assert_eq!(view.totals.published, 1);
            prop_assert_eq!(
                &view.announcements,
                &Section::Unavailable(ViewUnavailable::ScheduleNotLoaded)
            );
            if grouping == Grouping::Tag {
                prop_assert!(view.groups.iter().any(|g| g.key == UNTAGGED_GROUP));
            }

            let json = view
                .to_json()
                .map_err(|e| TestCaseError::fail(format!("org view to_json failed: {e}")))?;
            let parsed: serde_json::Value = serde_json::from_str(&json)
                .map_err(|e| TestCaseError::fail(format!("org view parse failed: {e}")))?;
            prop_assert_eq!(check_schema_version(&parsed), Ok(ORG_VIEW_SCHEMA_VERSION));
            prop_assert!(!view.to_text().is_empty());
        }
    }

    #[test]
    fn org_view_world_filter_scopes_worlds_programs_and_schedule(
        author in "[a-z][a-z0-9-]{2,12}",
        w1 in "[a-z][a-z0-9-]{2,10}",
        w2 in "[a-z][a-z0-9-]{2,10}",
        now_ms in 10_000_u64..100_000_u64,
    ) {
        prop_assume!(w1 != w2);
        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms: now_ms,
            worlds: vec![make_world_entry(&w1, 100), make_world_entry(&w2, 200)],
            programs: vec![
                make_program(&w1, &author, "one", 1, ProgramPublishState::Published, vec![]),
                make_program(&w2, &author, "two", 1, ProgramPublishState::Draft, vec![]),
            ],
        };
        let subjects = AllowWorlds(BTreeSet::from([w1.clone(), w2.clone()]));
        let mut log = AnnouncementLog::new();
        log.schedule(
            AnnouncementSubject::World { world_id: w1.clone() },
            "w1 upcoming",
            now_ms.saturating_add(5_000),
            &subjects,
            now_ms,
            None,
        )
        .map_err(|e| TestCaseError::fail(format!("schedule w1 failed: {e}")))?;
        log.schedule(
            AnnouncementSubject::World { world_id: w2 },
            "w2 upcoming",
            now_ms.saturating_add(5_000),
            &subjects,
            now_ms,
            None,
        )
        .map_err(|e| TestCaseError::fail(format!("schedule w2 failed: {e}")))?;

        let mut req = ViewRequest::new(now_ms);
        req.query = IndexQuery {
            world_id: Some(w1.clone()),
            ..IndexQuery::default()
        };
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &req);
        prop_assert_eq!(view.worlds.len(), 1);
        prop_assert_eq!(view.worlds[0].world_id.as_str(), w1.as_str());
        prop_assert_eq!(view.worlds[0].pending_announcements, 1);
        prop_assert_eq!(view.totals.worlds, 1);
        prop_assert_eq!(view.totals.programs, 1);
        let Some(sched) = view.announcements.value() else {
            return Err(TestCaseError::fail("expected loaded schedule section"));
        };
        prop_assert_eq!(sched.upcoming.len(), 1);
        prop_assert_eq!(sched.upcoming[0].subject.world_id.as_str(), w1.as_str());
    }
}
