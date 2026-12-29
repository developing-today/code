//! Property-based tests for `id_worlds::creator_org_views`.
//!
//! Covers schema version validation, `Section<T>` JSON representation,
//! grouping invariants (`World`, `State`, `Tag` with `UNTAGGED_GROUP` last),
//! `Totals` conservation across worlds and queries, world-filter scoping,
//! and `ScheduleSection` partitioning, ordering, and `recent_limit` truncation.

use std::collections::BTreeSet;

use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementLog, AnnouncementSubject, NoDelivery,
    PublishedSubjects,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexOrder, IndexQuery, IndexStatus, ProgramEntry,
    RebuildReason, Staleness, WorldEntry,
};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, UNTAGGED_GROUP, ViewRequest,
    ViewUnavailable, check_schema_version,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use proptest::prelude::*;

const TEST_AUTHOR: &str = "aa11bb22cc33dd44ee55ff66aa11bb22cc33dd44ee55ff66aa11bb22cc33dd44";

struct AlwaysPublished;

impl PublishedSubjects for AlwaysPublished {
    fn is_published(&self, _subject: &AnnouncementSubject) -> bool {
        true
    }
}

struct AlwaysDeliver;

impl AnnouncementDelivery for AlwaysDeliver {
    fn deliver(&mut self, _id: &str, _announcement: &Announcement) -> Result<(), String> {
        Ok(())
    }
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("alpha-world".to_owned()),
        Just("beta-world".to_owned()),
        Just("gamma-world".to_owned()),
    ]
}

fn tag_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("arcade".to_owned()),
        Just("puzzle".to_owned()),
        Just("social".to_owned()),
        Just("zen".to_owned()),
    ]
}

fn state_strategy() -> impl Strategy<Value = ProgramPublishState> {
    prop_oneof![
        Just(ProgramPublishState::Draft),
        Just(ProgramPublishState::Published),
    ]
}

fn grouping_strategy() -> impl Strategy<Value = Grouping> {
    prop_oneof![
        Just(Grouping::World),
        Just(Grouping::State),
        Just(Grouping::Tag),
    ]
}

fn order_strategy() -> impl Strategy<Value = IndexOrder> {
    prop_oneof![
        Just(IndexOrder::Name),
        Just(IndexOrder::World),
        Just(IndexOrder::RecentActivity),
    ]
}

fn make_program_entry(
    world_id: String,
    idx: usize,
    version: u64,
    state: ProgramPublishState,
    tags: Vec<String>,
    installed: bool,
    active: bool,
) -> ProgramEntry {
    let name = format!("prog-{idx}");
    let content_hash = format!(
        "{:064x}",
        (idx as u64).wrapping_mul(997).wrapping_add(version)
    );
    ProgramEntry {
        world_id,
        program: ProgramIdentity {
            author: TEST_AUTHOR.to_owned(),
            name,
            version,
            content_hash,
        },
        state,
        description: Some(format!("desc-{idx}")),
        tags,
        installed: installed || active,
        active,
    }
}

fn make_index(
    built_at_ms: u64,
    specs: Vec<(String, u64, ProgramPublishState, Vec<String>, bool, bool)>,
) -> AuthorIndex {
    let world_ids = ["alpha-world", "beta-world", "gamma-world"];
    let worlds = world_ids
        .iter()
        .enumerate()
        .map(|(i, wid)| WorldEntry {
            world_id: (*wid).to_owned(),
            journal_bytes: 128 + (i as u64) * 32,
            journal_entries: 4 + i as u64,
            journal_version: 12,
            torn_tail: i == 2,
            installs: i as u64,
            active_module: None,
            last_activity_ms: if i == 0 {
                None
            } else {
                Some(built_at_ms.saturating_sub((i as u64) * 1_000))
            },
        })
        .collect();

    let programs = specs
        .into_iter()
        .enumerate()
        .map(|(idx, (wid, ver, st, mut tags, inst, act))| {
            tags.sort();
            tags.dedup();
            make_program_entry(wid, idx, ver, st, tags, inst, act)
        })
        .collect();

    AuthorIndex {
        schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
        author: TEST_AUTHOR.to_owned(),
        built_at_ms,
        worlds,
        programs,
    }
}

proptest! {
    #[test]
    fn totals_conserve_program_and_world_counts_across_groupings(
        built_at_ms in 10_000u64..1_000_000u64,
        now_ms in 10_000u64..1_000_000u64,
        grouping in grouping_strategy(),
        order in order_strategy(),
        world_filter in proptest::option::of(world_id_strategy()),
        state_filter in proptest::option::of(state_strategy()),
        specs in prop::collection::vec(
            (
                world_id_strategy(),
                1u64..20u64,
                state_strategy(),
                prop::collection::vec(tag_strategy(), 0..4),
                any::<bool>(),
                any::<bool>(),
            ),
            0..25,
        ),
    ) {
        let index = make_index(built_at_ms, specs);
        let request = ViewRequest {
            query: IndexQuery {
                text: None,
                tag: None,
                state: state_filter,
                world_id: world_filter.clone(),
                order,
            },
            grouping,
            now_ms,
            recent_limit: 5,
        };
        let status = IndexStatus::Fresh;
        let view = OrganizationView::build(&index, &status, None, &request);

        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(view.generated_at_ms, now_ms);
        prop_assert_eq!(view.grouping, grouping);
        prop_assert_eq!(view.totals.worlds, view.worlds.len() as u64);
        prop_assert_eq!(
            view.totals.programs,
            view.totals.drafts.saturating_add(view.totals.published)
        );
        prop_assert!(view.totals.installed <= view.totals.programs);
        prop_assert!(view.totals.active <= view.totals.programs);

        let sum_world_programs: u64 = view.worlds.iter().map(|w| w.programs).sum();
        let sum_world_drafts: u64 = view.worlds.iter().map(|w| w.drafts).sum();
        let sum_world_published: u64 = view.worlds.iter().map(|w| w.published).sum();
        prop_assert_eq!(sum_world_programs, view.totals.programs);
        prop_assert_eq!(sum_world_drafts, view.totals.drafts);
        prop_assert_eq!(sum_world_published, view.totals.published);

        if let Some(ref wf) = world_filter {
            for w in &view.worlds {
                prop_assert_eq!(&w.world_id, wf);
            }
        }

        match grouping {
            Grouping::World | Grouping::State => {
                let grouped_total: u64 = view
                    .groups
                    .iter()
                    .map(|g| g.programs.len() as u64)
                    .sum();
                prop_assert_eq!(grouped_total, view.totals.programs);
            }
            Grouping::Tag => {
                if let Some(pos) = view.groups.iter().position(|g| g.key == UNTAGGED_GROUP) {
                    prop_assert_eq!(pos + 1, view.groups.len());
                }
                for group in &view.groups {
                    for p in &group.programs {
                        if group.key == UNTAGGED_GROUP {
                            prop_assert!(p.tags.is_empty());
                        } else {
                            prop_assert!(p.tags.contains(&group.key));
                        }
                    }
                }
            }
        }

        // Without schedule, announcements must serialize as unavailable with reason.
        prop_assert!(view.announcements.value().is_none());
        let Ok(json_str) = view.to_json() else {
            return Err(TestCaseError::fail("to_json failed"));
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&json_str) else {
            return Err(TestCaseError::fail("to_json output did not parse"));
        };
        prop_assert_eq!(check_schema_version(&val), Ok(ORG_VIEW_SCHEMA_VERSION));
        prop_assert_eq!(&val["announcements"]["value"], &serde_json::Value::Null);
        prop_assert_eq!(
            &val["announcements"]["reason"],
            &serde_json::Value::String("schedule_not_loaded".to_owned())
        );

        // Text rendering never panics and embeds schema version and author prefix.
        let text = view.to_text();
        prop_assert!(text.contains(&format!("(schema {})", ORG_VIEW_SCHEMA_VERSION)), "assertion failed");
        prop_assert!(text.contains(&TEST_AUTHOR[..12]));
        prop_assert!(text.contains(ViewUnavailable::ScheduleNotLoaded.describe()));
    }

    #[test]
    fn check_schema_version_accepts_current_with_extra_fields_and_rejects_others(
        version in any::<u64>(),
        extra_key in "[a-z_]{1,12}",
        extra_val in any::<i64>(),
    ) {
        let mut obj = serde_json::Map::new();
        obj.insert("schema_version".to_owned(), serde_json::Value::from(version));
        if extra_key != "schema_version" {
            obj.insert(extra_key, serde_json::Value::from(extra_val));
        }
        let val = serde_json::Value::Object(obj);
        if version == u64::from(ORG_VIEW_SCHEMA_VERSION) {
            prop_assert_eq!(check_schema_version(&val), Ok(ORG_VIEW_SCHEMA_VERSION));
        } else {
            prop_assert_eq!(check_schema_version(&val), Err(Some(version)));
        }

        let missing = serde_json::json!({"other": 1});
        prop_assert_eq!(check_schema_version(&missing), Err(None));
    }

    #[test]
    fn schedule_section_partitions_upcoming_overdue_pending_and_recent_limit(
        now_ms in 50_000u64..500_000u64,
        recent_limit in 0usize..8usize,
        offsets in prop::collection::vec((-30_000i64..30_000i64, 0u8..4u8), 0..16),
    ) {
        let index = make_index(now_ms, Vec::new());
        let mut log = AnnouncementLog::new();
        let subjects = AlwaysPublished;
        let mut ids = Vec::new();

        for (i, &(delta, action)) in offsets.iter().enumerate() {
            let due_at_ms = if delta >= 0 {
                now_ms.saturating_add(delta as u64)
            } else {
                now_ms.saturating_sub(delta.unsigned_abs())
            };
            let scheduled_at_ms = due_at_ms.saturating_sub(5_000);
            let subject = AnnouncementSubject::World {
                world_id: "alpha-world".to_owned(),
            };
            let msg = format!("notice-{i}");
            let Ok(id) = log.schedule(subject, &msg, due_at_ms, &subjects, scheduled_at_ms, None) else {
                continue;
            };
            ids.push((id, due_at_ms, action));
        }

        // Apply deterministic state transitions: 0 = keep scheduled, 1 = cancel,
        // 2 = evaluate with NoDelivery (delivery pending if due), 3 = evaluate with AlwaysDeliver.
        for (id, due_at_ms, action) in &ids {
            match action {
                1 => {
                    let _ = log.cancel(id, now_ms.saturating_sub(1), None);
                }
                2 if *due_at_ms <= now_ms => {
                    let mut no_delivery = NoDelivery;
                    let _ = log.evaluate(now_ms, &subjects, &mut no_delivery, None);
                }
                3 if *due_at_ms <= now_ms => {
                    let mut deliver = AlwaysDeliver;
                    let _ = log.evaluate(now_ms, &subjects, &mut deliver, None);
                }
                _ => {}
            }
        }

        let request = ViewRequest {
            query: IndexQuery::default(),
            grouping: Grouping::World,
            now_ms,
            recent_limit,
        };
        let status = IndexStatus::Rebuilt(RebuildReason::Stale(Staleness {
            changed: vec!["alpha-world".to_owned()],
            added: Vec::new(),
            removed: Vec::new(),
        }));
        let view = OrganizationView::build(&index, &status, Some(&log), &request);

        let Section::Known(schedule) = &view.announcements else {
            return Err(TestCaseError::fail("expected Known schedule section"));
        };

        // Upcoming are all >= now_ms; overdue are all < now_ms.
        for row in &schedule.upcoming {
            prop_assert!(row.due_at_ms >= now_ms);
            prop_assert_eq!(row.state, "scheduled");
        }
        for row in &schedule.overdue {
            prop_assert!(row.due_at_ms < now_ms);
            prop_assert_eq!(row.state, "scheduled");
        }
        for row in &schedule.delivery_pending {
            prop_assert_eq!(row.state, "fired");
            prop_assert!(row.delivered_at_ms.is_none());
        }
        prop_assert!(schedule.recent.len() <= recent_limit);

        // Pending announcements on alpha-world equals upcoming + overdue.
        let expected_pending = (schedule.upcoming.len() + schedule.overdue.len()) as u64;
        if let Some(alpha) = view.worlds.iter().find(|w| w.world_id == "alpha-world") {
            prop_assert_eq!(alpha.pending_announcements, expected_pending);
        }

        // No duplicate announcement IDs across buckets.
        let mut seen = BTreeSet::new();
        for row in schedule
            .upcoming
            .iter()
            .chain(schedule.overdue.iter())
            .chain(schedule.delivery_pending.iter())
            .chain(schedule.recent.iter())
        {
            prop_assert!(seen.insert(row.id.clone()));
        }

        // Total represented entries + recent_omitted == log.len().
        let accounted = schedule.upcoming.len()
            + schedule.overdue.len()
            + schedule.delivery_pending.len()
            + schedule.recent.len()
            + schedule.recent_omitted as usize;
        prop_assert_eq!(accounted, log.len());
    }
}
