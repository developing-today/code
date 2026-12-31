//! Property-based edge-case tests for [`id_worlds::creator_org_views`].
//!
//! Exercises schema-version checking, totals and grouping invariants across
//! `Grouping::{World, State, Tag}`, `Section::Unavailable` JSON serialization,
//! schedule bucketing (`upcoming`, `overdue`, `recent` + `recent_omitted`),
//! and JSON/text rendering consistency.

use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementLog, AnnouncementSubject, NoDelivery,
    PublishedSubjects,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexStatus, ProgramEntry, RebuildReason, Staleness,
    WorldEntry,
};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, UNTAGGED_GROUP, ViewRequest,
    ViewUnavailable, check_schema_version,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use proptest::prelude::*;

const AUTHOR_HEX: &str = "aa11bb22cc33dd44ee55ff66aa11bb22cc33dd44ee55ff66aa11bb22cc33dd44";
const BASE_NOW_MS: u64 = 1_800_000_000_000;

struct AllPublished;

impl PublishedSubjects for AllPublished {
    fn is_published(&self, _subject: &AnnouncementSubject) -> bool {
        true
    }
}

struct AcceptAll;

impl AnnouncementDelivery for AcceptAll {
    fn deliver(&mut self, _id: &str, _announcement: &Announcement) -> Result<(), String> {
        Ok(())
    }
}

fn arb_grouping() -> impl Strategy<Value = Grouping> {
    prop_oneof![
        Just(Grouping::World),
        Just(Grouping::State),
        Just(Grouping::Tag),
    ]
}

fn arb_state() -> impl Strategy<Value = ProgramPublishState> {
    prop_oneof![
        Just(ProgramPublishState::Draft),
        Just(ProgramPublishState::Published),
    ]
}

fn make_world(id: &str) -> WorldEntry {
    WorldEntry {
        world_id: id.to_owned(),
        journal_bytes: 128,
        journal_entries: 4,
        journal_version: 1,
        torn_tail: false,
        installs: 1,
        active_module: None,
        last_activity_ms: Some(BASE_NOW_MS - 1_000),
    }
}

fn make_program(
    world_id: &str,
    idx: usize,
    state: ProgramPublishState,
    installed: bool,
    active: bool,
    tags: Vec<String>,
) -> ProgramEntry {
    let version = u64::try_from(idx + 1).unwrap_or(1);
    ProgramEntry {
        world_id: world_id.to_owned(),
        program: ProgramIdentity {
            author: AUTHOR_HEX.to_owned(),
            name: format!("prog-{idx}"),
            version,
            content_hash: format!("{version:064x}"),
        },
        state,
        description: None,
        tags,
        installed,
        active,
    }
}

proptest! {
    #[test]
    fn check_schema_version_accepts_only_current_major(
        bad_version in any::<u64>().prop_filter("not current", |v| *v != u64::from(ORG_VIEW_SCHEMA_VERSION)),
        extra_key in "[a-z_]{1,12}",
    ) {
        let valid = serde_json::json!({
            "schema_version": ORG_VIEW_SCHEMA_VERSION,
            extra_key: 123
        });
        prop_assert_eq!(check_schema_version(&valid), Ok(ORG_VIEW_SCHEMA_VERSION));

        let wrong_ver = serde_json::json!({ "schema_version": bad_version });
        prop_assert_eq!(check_schema_version(&wrong_ver), Err(Some(bad_version)));

        let missing = serde_json::json!({ "other": 1 });
        prop_assert_eq!(check_schema_version(&missing), Err(None));

        let wrong_type = serde_json::json!({ "schema_version": "1" });
        prop_assert_eq!(check_schema_version(&wrong_type), Err(None));
    }

    #[test]
    fn organization_view_totals_and_grouping_invariants(
        specs in proptest::collection::vec(
            (
                0_usize..3,
                arb_state(),
                any::<bool>(),
                any::<bool>(),
                proptest::collection::btree_set(prop_oneof![Just("alpha"), Just("beta"), Just("gamma")], 0..=3),
            ),
            0..=8,
        ),
        grouping in arb_grouping(),
        filter_world in proptest::option::of(0_usize..3),
    ) {
        let world_names = ["w-alpha", "w-beta", "w-gamma"];
        let programs: Vec<ProgramEntry> = specs
            .into_iter()
            .enumerate()
            .map(|(idx, (w_idx, state, installed, active, tag_set))| {
                let tags = tag_set.into_iter().map(str::to_owned).collect();
                make_program(world_names[w_idx], idx, state, installed, active, tags)
            })
            .collect();

        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: AUTHOR_HEX.to_owned(),
            built_at_ms: BASE_NOW_MS - 500,
            worlds: world_names.iter().map(|w| make_world(w)).collect(),
            programs,
        };

        let mut req = ViewRequest::new(BASE_NOW_MS);
        req.grouping = grouping;
        if let Some(w_idx) = filter_world {
            req.query.world_id = Some(world_names[w_idx].to_owned());
        }

        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);

        // Totals arithmetic invariants.
        prop_assert_eq!(view.totals.drafts + view.totals.published, view.totals.programs);
        prop_assert_eq!(
            view.totals.worlds,
            u64::try_from(view.worlds.len()).unwrap_or(u64::MAX)
        );
        let world_prog_sum: u64 = view.worlds.iter().map(|w| w.programs).sum();
        prop_assert_eq!(world_prog_sum, view.totals.programs);

        // Grouping invariants.
        match grouping {
            Grouping::World => {
                let grouped_count: u64 = view
                    .groups
                    .iter()
                    .map(|g| u64::try_from(g.programs.len()).unwrap_or(u64::MAX))
                    .sum();
                prop_assert_eq!(grouped_count, view.totals.programs);
                for pair in view.groups.windows(2) {
                    prop_assert!(pair[0].key < pair[1].key);
                }
            }
            Grouping::State => {
                let grouped_count: u64 = view
                    .groups
                    .iter()
                    .map(|g| u64::try_from(g.programs.len()).unwrap_or(u64::MAX))
                    .sum();
                prop_assert_eq!(grouped_count, view.totals.programs);
                for g in &view.groups {
                    prop_assert!(g.key == "draft" || g.key == "published");
                }
            }
            Grouping::Tag => {
                if let Some(pos) = view.groups.iter().position(|g| g.key == UNTAGGED_GROUP) {
                    prop_assert_eq!(pos, view.groups.len() - 1);
                }
            }
        }

        // Unavailable schedule serializes with null value and reason.
        prop_assert_eq!(
            &view.announcements,
            &Section::Unavailable(ViewUnavailable::ScheduleNotLoaded)
        );
        let json_str = match view.to_json() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("to_json: {err}"))),
        };
        let parsed: serde_json::Value = match serde_json::from_str(&json_str) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("parse json: {err}"))),
        };
        prop_assert_eq!(check_schema_version(&parsed), Ok(ORG_VIEW_SCHEMA_VERSION));
        prop_assert_eq!(&parsed["announcements"]["value"], &serde_json::Value::Null);
        prop_assert_eq!(parsed["announcements"]["reason"].clone(), "schedule_not_loaded");
    }

    #[test]
    fn organization_view_schedule_bucketing_and_recent_limit(
        upcoming_count in 0_usize..=3,
        overdue_count in 0_usize..=3,
        finished_count in 0_usize..=5,
        recent_limit in 0_usize..=4,
    ) {
        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: AUTHOR_HEX.to_owned(),
            built_at_ms: BASE_NOW_MS - 500,
            worlds: vec![make_world("quiz-hall")],
            programs: Vec::new(),
        };

        let mut log = AnnouncementLog::new();
        let sched_at = BASE_NOW_MS - 10_000;

        // Finished (delivered) announcements.
        for i in 0..finished_count {
            let offset = u64::try_from(i).unwrap_or(0);
            if let Err(err) = log.schedule(
                AnnouncementSubject::World {
                    world_id: "quiz-hall".to_owned(),
                },
                &format!("done-{i}"),
                sched_at + 10 + offset,
                &AllPublished,
                sched_at,
                None,
            ) {
                return Err(TestCaseError::fail(format!("schedule done: {err}")));
            }
        }
        let mut accept = AcceptAll;
        if let Err(err) = log.evaluate(sched_at + 100, &AllPublished, &mut accept, None) {
            return Err(TestCaseError::fail(format!("eval done: {err}")));
        }

        // Overdue (scheduled with due_at_ms < BASE_NOW_MS, not evaluated since).
        for i in 0..overdue_count {
            let offset = u64::try_from(i).unwrap_or(0);
            if let Err(err) = log.schedule(
                AnnouncementSubject::World {
                    world_id: "quiz-hall".to_owned(),
                },
                &format!("overdue-{i}"),
                BASE_NOW_MS - 500 + offset,
                &AllPublished,
                sched_at,
                None,
            ) {
                return Err(TestCaseError::fail(format!("schedule overdue: {err}")));
            }
        }

        // Upcoming (scheduled with due_at_ms >= BASE_NOW_MS).
        for i in 0..upcoming_count {
            let offset = u64::try_from(i).unwrap_or(0);
            if let Err(err) = log.schedule(
                AnnouncementSubject::World {
                    world_id: "quiz-hall".to_owned(),
                },
                &format!("upcoming-{i}"),
                BASE_NOW_MS + offset,
                &AllPublished,
                sched_at,
                None,
            ) {
                return Err(TestCaseError::fail(format!("schedule upcoming: {err}")));
            }
        }

        let mut req = ViewRequest::new(BASE_NOW_MS);
        req.recent_limit = recent_limit;
        let status = IndexStatus::Rebuilt(RebuildReason::Stale(Staleness {
            changed: vec!["quiz-hall".to_owned()],
            added: Vec::new(),
            removed: Vec::new(),
        }));

        let view = OrganizationView::build(&index, &status, Some(&log), &req);
        let Some(sched) = view.announcements.value() else {
            return Err(TestCaseError::fail("expected known schedule section"));
        };

        prop_assert_eq!(sched.upcoming.len(), upcoming_count);
        prop_assert_eq!(sched.overdue.len(), overdue_count);
        prop_assert!(sched.recent.len() <= recent_limit);
        let total_recent = u64::try_from(sched.recent.len())
            .unwrap_or(u64::MAX)
            .saturating_add(sched.recent_omitted);
        prop_assert_eq!(total_recent, u64::try_from(finished_count).unwrap_or(u64::MAX));

        // Verify pending count on world row equals upcoming + overdue.
        let expected_pending = u64::try_from(upcoming_count + overdue_count).unwrap_or(u64::MAX);
        prop_assert_eq!(view.worlds[0].pending_announcements, expected_pending);

        // Text rendering includes schema version and rebuilt status without panicking.
        let text = view.to_text();
        let schema_marker = format!("schema {ORG_VIEW_SCHEMA_VERSION}");
        prop_assert!(text.contains(&schema_marker));
        prop_assert!(text.contains("rebuilt (the stored index was stale"));
        let _ = NoDelivery;
    }
}
