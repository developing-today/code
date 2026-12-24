#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests pairing `creator_index`,
//! `creator_announcements`, and `creator_org_views` (`pkgs/id/crates/id-worlds`).
//!
//! Verifies that `AnnouncementLog` scheduling, late-firing, cancellation, and
//! delivery-retry state machines project accurately into `OrganizationView::build`
//! across all `Grouping` modes (`World`, `State`, `Tag`), that world-filter
//! queries scope totals, worlds, and schedule sections consistently, and that
//! unloaded schedules serialize as `Section::Unavailable(ScheduleNotLoaded)`.

use std::collections::BTreeSet;

use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementError, AnnouncementLog, AnnouncementState,
    AnnouncementSubject, EvaluationOutcome, NoDelivery, ON_TIME_GRACE_MS, PublishedSubjects,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexQuery, IndexStatus, ProgramEntry, RebuildReason,
    WorldEntry,
};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, UNTAGGED_GROUP, ViewRequest,
    ViewUnavailable,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use proptest::prelude::*;

struct StaticPublished {
    worlds: BTreeSet<String>,
}

impl PublishedSubjects for StaticPublished {
    fn is_published(&self, subject: &AnnouncementSubject) -> bool {
        self.worlds.contains(subject.world_id())
    }
}

struct AcceptingDelivery {
    delivered_ids: Vec<String>,
}

impl AnnouncementDelivery for AcceptingDelivery {
    fn deliver(&mut self, id: &str, _announcement: &Announcement) -> Result<(), String> {
        self.delivered_ids.push(id.to_owned());
        Ok(())
    }
}

fn author_hex() -> String {
    "a".repeat(64)
}

fn content_hash_hex(seed: u8) -> String {
    format!("{seed:02x}").repeat(32)
}

fn make_program(
    world_id: &str,
    name: &str,
    version: u64,
    hash_seed: u8,
    state: ProgramPublishState,
    tags: Vec<String>,
    installed: bool,
    active: bool,
) -> ProgramEntry {
    ProgramEntry {
        world_id: world_id.to_owned(),
        program: ProgramIdentity {
            author: author_hex(),
            name: name.to_owned(),
            version,
            content_hash: content_hash_hex(hash_seed),
        },
        state,
        description: None,
        tags,
        installed,
        active,
    }
}

fn make_world(world_id: &str) -> WorldEntry {
    WorldEntry {
        world_id: world_id.to_owned(),
        journal_bytes: 128,
        journal_entries: 2,
        journal_version: 1,
        torn_tail: false,
        installs: 0,
        active_module: None,
        last_activity_ms: Some(1_000),
    }
}

proptest! {
    /// Scheduling announcements against published worlds partitions them
    /// cleanly into `upcoming` vs `overdue` in `OrganizationView::build` based
    /// on `request.now_ms`, and counts every still-scheduled entry in
    /// `WorldRow::pending_announcements`.
    #[test]
    fn org_view_partitions_upcoming_and_overdue_and_counts_pending(
        now_ms in 100_000u64..1_000_000,
        offsets in prop::collection::vec(-50_000i64..50_000, 1..8),
    ) {
        let mut worlds = BTreeSet::new();
        worlds.insert("world-a".to_owned());
        let subjects = StaticPublished { worlds };

        let mut log = AnnouncementLog::new();
        let mut expected_upcoming = 0usize;
        let mut expected_overdue = 0usize;

        for (i, offset) in offsets.iter().enumerate() {
            let due_at_ms = if *offset >= 0 {
                now_ms.saturating_add(*offset as u64)
            } else {
                now_ms.saturating_sub(offset.unsigned_abs())
            };
            // Schedule at a time <= due_at_ms so schedule() accepts it.
            let sched_at = due_at_ms.saturating_sub(1_000);
            let msg = format!("notice-{i}");
            let res = log.schedule(
                AnnouncementSubject::World {
                    world_id: "world-a".to_owned(),
                },
                &msg,
                due_at_ms,
                &subjects,
                sched_at,
                None,
            );
            prop_assert!(res.is_ok());
            if due_at_ms <= now_ms {
                expected_overdue += 1;
            } else {
                expected_upcoming += 1;
            }
        }

        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author_hex(),
            built_at_ms: now_ms,
            worlds: vec![make_world("world-a")],
            programs: Vec::new(),
        };
        let req = ViewRequest::new(now_ms);
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &req);

        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(view.worlds.len(), 1);
        prop_assert_eq!(view.worlds[0].pending_announcements, offsets.len() as u64);

        let Section::Known(schedule) = view.announcements else {
            return Err(TestCaseError::fail("expected Known schedule section"));
        };
        prop_assert_eq!(schedule.upcoming.len(), expected_upcoming);
        prop_assert_eq!(schedule.overdue.len(), expected_overdue);
        prop_assert!(schedule.delivery_pending.is_empty());
        prop_assert!(schedule.recent.is_empty());
    }

    /// Evaluating a due announcement with `NoDelivery` moves it to
    /// `delivery_pending` and sets `fired_late` iff `late_by_ms > ON_TIME_GRACE_MS`;
    /// a subsequent evaluation with an accepting delivery channel moves it into
    /// `recent` as `delivered` without re-firing.
    #[test]
    fn late_fire_delivery_pending_then_delivered_projects_to_org_view(
        due_at_ms in 100_000u64..1_000_000,
        delay_ms in 0u64..(ON_TIME_GRACE_MS * 3),
        deliver_delta_ms in 1u64..10_000,
    ) {
        let mut worlds = BTreeSet::new();
        worlds.insert("world-a".to_owned());
        let subjects = StaticPublished { worlds };

        let mut log = AnnouncementLog::new();
        let id = log
            .schedule(
                AnnouncementSubject::World {
                    world_id: "world-a".to_owned(),
                },
                "release live",
                due_at_ms,
                &subjects,
                due_at_ms.saturating_sub(500),
                None,
            )
            .map_err(|err| TestCaseError::fail(format!("schedule failed: {err}")))?;

        let fire_at = due_at_ms + delay_ms;
        let outcomes = log
            .evaluate(fire_at, &subjects, &mut NoDelivery, None)
            .map_err(|err| TestCaseError::fail(format!("evaluate NoDelivery failed: {err}")))?;
        prop_assert_eq!(outcomes.len(), 1);
        prop_assert!(matches!(
            &outcomes[0],
            EvaluationOutcome::FiredDeliveryPending { id: oid, late_by_ms, .. }
                if oid == &id && *late_by_ms == delay_ms
        ), "assertion failed");

        let expected_late = delay_ms > ON_TIME_GRACE_MS;
        let entry = log
            .get(&id)
            .ok_or_else(|| TestCaseError::fail("entry missing after fire"))?;
        prop_assert_eq!(entry.state.is_late(), expected_late);

        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author_hex(),
            built_at_ms: fire_at,
            worlds: vec![make_world("world-a")],
            programs: Vec::new(),
        };
        let view_pending =
            OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &ViewRequest::new(fire_at));
        let Section::Known(sched_pending) = view_pending.announcements else {
            return Err(TestCaseError::fail("expected Known schedule"));
        };
        prop_assert_eq!(sched_pending.delivery_pending.len(), 1);
        prop_assert_eq!(sched_pending.delivery_pending[0].state, "fired");
        prop_assert_eq!(sched_pending.delivery_pending[0].late, expected_late);
        prop_assert_eq!(sched_pending.fired_late, u64::from(expected_late));

        // Now deliver with an accepting channel.
        let deliver_at = fire_at + deliver_delta_ms;
        let mut delivery = AcceptingDelivery {
            delivered_ids: Vec::new(),
        };
        let outcomes2 = log
            .evaluate(deliver_at, &subjects, &mut delivery, None)
            .map_err(|err| TestCaseError::fail(format!("evaluate delivery failed: {err}")))?;
        prop_assert_eq!(outcomes2.len(), 1);
        prop_assert_eq!(delivery.delivered_ids, vec![id]);

        let view_done = OrganizationView::build(
            &index,
            &IndexStatus::Fresh,
            Some(&log),
            &ViewRequest::new(deliver_at),
        );
        let Section::Known(sched_done) = view_done.announcements else {
            return Err(TestCaseError::fail("expected Known schedule"));
        };
        prop_assert!(sched_done.delivery_pending.is_empty());
        prop_assert_eq!(sched_done.recent.len(), 1);
        prop_assert_eq!(sched_done.recent[0].state, "delivered");
        prop_assert_eq!(sched_done.recent[0].delivered_at_ms, Some(deliver_at));
    }

    /// Cancelling a scheduled announcement moves it to `Cancelled` and refuses
    /// double cancellation; unpublishing a subject before `due_at_ms` causes
    /// `evaluate` to record `Skipped` instead of firing.
    #[test]
    fn cancel_and_unpublish_skip_never_fire_announcement(
        due_at_ms in 50_000u64..500_000,
        cancel_first in any::<bool>(),
    ) {
        let mut worlds = BTreeSet::new();
        worlds.insert("world-a".to_owned());
        let subjects_pub = StaticPublished { worlds };
        let subjects_empty = StaticPublished {
            worlds: BTreeSet::new(),
        };

        let mut log = AnnouncementLog::new();
        let id = log
            .schedule(
                AnnouncementSubject::World {
                    world_id: "world-a".to_owned(),
                },
                "event",
                due_at_ms,
                &subjects_pub,
                due_at_ms - 1_000,
                None,
            )
            .map_err(|err| TestCaseError::fail(format!("schedule failed: {err}")))?;

        let mut delivery = AcceptingDelivery {
            delivered_ids: Vec::new(),
        };
        if cancel_first {
            log.cancel(&id, due_at_ms - 500, None)
                .map_err(|err| TestCaseError::fail(format!("cancel failed: {err}")))?;
            // Double cancel must fail with NotScheduled.
            let second = log.cancel(&id, due_at_ms - 400, None);
            prop_assert!(matches!(second, Err(AnnouncementError::NotScheduled { .. })), "assertion failed");

            let outcomes = log
                .evaluate(due_at_ms + 1_000, &subjects_pub, &mut delivery, None)
                .map_err(|err| TestCaseError::fail(format!("eval failed: {err}")))?;
            prop_assert!(outcomes.is_empty());
            prop_assert!(delivery.delivered_ids.is_empty());
            prop_assert!(matches!(
                log.get(&id).map(|e| &e.state),
                Some(AnnouncementState::Cancelled { .. })
            ), "assertion failed");
        } else {
            let outcomes = log
                .evaluate(due_at_ms + 1_000, &subjects_empty, &mut delivery, None)
                .map_err(|err| TestCaseError::fail(format!("eval failed: {err}")))?;
            prop_assert_eq!(outcomes.len(), 1);
            prop_assert!(delivery.delivered_ids.is_empty());
            prop_assert!(matches!(
                log.get(&id).map(|e| &e.state),
                Some(AnnouncementState::Skipped { .. })
            ), "assertion failed");
        }
    }

    /// `OrganizationView::build` totals (`programs == drafts + published`,
    /// `installed`, `active`) remain invariant across `Grouping::World`,
    /// `Grouping::State`, and `Grouping::Tag`, and untagged programs appear
    /// under `UNTAGGED_GROUP`.
    #[test]
    fn org_view_totals_and_grouping_invariants(
        draft_count in 0usize..5,
        pub_count in 0usize..5,
        has_tag in any::<bool>(),
    ) {
        let mut programs = Vec::new();
        for i in 0..draft_count {
            programs.push(make_program(
                "world-a",
                &format!("draft-{i}"),
                1,
                (i as u8) + 1,
                ProgramPublishState::Draft,
                Vec::new(),
                false,
                false,
            ));
        }
        for i in 0..pub_count {
            let tags = if has_tag {
                vec!["arcade".to_owned()]
            } else {
                Vec::new()
            };
            programs.push(make_program(
                "world-b",
                &format!("pub-{i}"),
                1,
                (i as u8) + 50,
                ProgramPublishState::Published,
                tags,
                true,
                i == 0,
            ));
        }

        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author_hex(),
            built_at_ms: 10_000,
            worlds: vec![make_world("world-a"), make_world("world-b")],
            programs,
        };

        for grouping in [Grouping::World, Grouping::State, Grouping::Tag] {
            let mut req = ViewRequest::new(10_000);
            req.grouping = grouping;
            let view = OrganizationView::build(
                &index,
                &IndexStatus::Rebuilt(RebuildReason::Missing),
                None,
                &req,
            );
            prop_assert_eq!(view.totals.worlds, 2);
            prop_assert_eq!(view.totals.drafts, draft_count as u64);
            prop_assert_eq!(view.totals.published, pub_count as u64);
            prop_assert_eq!(view.totals.programs, (draft_count + pub_count) as u64);
            prop_assert_eq!(view.totals.installed, pub_count as u64);
            prop_assert_eq!(view.totals.active, u64::from(pub_count > 0));
            prop_assert_eq!(
                &view.announcements,
                &Section::Unavailable(ViewUnavailable::ScheduleNotLoaded)
            );
            if grouping == Grouping::Tag && (draft_count > 0 || (pub_count > 0 && !has_tag)) {
                prop_assert!(view.groups.iter().any(|g| g.key == UNTAGGED_GROUP));
            }
            let json = view
                .to_json()
                .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
            prop_assert!(json.contains("schedule_not_loaded"));
        }
    }

    /// Filtering `ViewRequest.query.world_id` scopes `worlds`, `totals`, and
    /// `announcements` strictly to the chosen world while excluding sibling
    /// worlds and their scheduled announcements.
    #[test]
    fn org_view_world_filter_scopes_worlds_and_announcements(
        a_notices in 0usize..4,
        b_notices in 0usize..4,
    ) {
        let mut worlds = BTreeSet::new();
        worlds.insert("world-a".to_owned());
        worlds.insert("world-b".to_owned());
        let subjects = StaticPublished { worlds };
        let mut log = AnnouncementLog::new();
        for i in 0..a_notices {
            log.schedule(
                AnnouncementSubject::World {
                    world_id: "world-a".to_owned(),
                },
                &format!("a-{i}"),
                20_000 + (i as u64) * 100,
                &subjects,
                10_000,
                None,
            )
            .map_err(|err| TestCaseError::fail(format!("sched a failed: {err}")))?;
        }
        for i in 0..b_notices {
            log.schedule(
                AnnouncementSubject::World {
                    world_id: "world-b".to_owned(),
                },
                &format!("b-{i}"),
                20_000 + (i as u64) * 100,
                &subjects,
                10_000,
                None,
            )
            .map_err(|err| TestCaseError::fail(format!("sched b failed: {err}")))?;
        }

        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author_hex(),
            built_at_ms: 10_000,
            worlds: vec![make_world("world-a"), make_world("world-b")],
            programs: Vec::new(),
        };
        let mut req = ViewRequest::new(15_000);
        req.query = IndexQuery {
            world_id: Some("world-a".to_owned()),
            ..IndexQuery::default()
        };
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &req);
        prop_assert_eq!(view.totals.worlds, 1);
        prop_assert_eq!(view.worlds.len(), 1);
        prop_assert_eq!(view.worlds[0].world_id.as_str(), "world-a");
        prop_assert_eq!(view.worlds[0].pending_announcements, a_notices as u64);
        let Section::Known(schedule) = view.announcements else {
            return Err(TestCaseError::fail("expected Known schedule"));
        };
        prop_assert_eq!(schedule.upcoming.len(), a_notices);
        prop_assert!(
            schedule
                .upcoming
                .iter()
                .all(|row| row.subject.world_id == "world-a")
        );
    }
}
