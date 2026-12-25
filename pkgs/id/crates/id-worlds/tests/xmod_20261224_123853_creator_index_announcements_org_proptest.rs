#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests pairing `creator_index`,
//! `creator_announcements`, and `creator_org_views` (`pkgs/id/crates/id-worlds`,
//! audit run `20261224-123853`).
//!
//! Exercises:
//! 1. `AuthorIndex` JSON round-trips, `fresh_or_rebuild` staleness transitions,
//!    and `OrganizationView::build` `IndexSource` / `check_schema_version` invariants.
//! 2. `AnnouncementLog` JSONL persistence (`schedule`, `cancel`, `evaluate` at
//!    `ON_TIME_GRACE_MS` boundaries with `NoDelivery` failure retention, `load`
//!    replay equivalence) projected into `OrganizationView::build` across all
//!    `Grouping` modes (`World`, `State`, `Tag`) and `recent_limit` caps.
//! 3. `AuthorIndex::search` ordering (`Name`, `World`, `RecentActivity`) and
//!    case-insensitive filter consistency with world-scoped `OrganizationView`
//!    totals and schedule filtering.

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementLog, AnnouncementState, AnnouncementSubject,
    EvaluationOutcome, NoDelivery, ON_TIME_GRACE_MS, PublishedSubjects,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexOrder, IndexQuery, IndexStatus, ProgramEntry,
    RebuildReason, WorldEntry, fresh_or_rebuild,
};
use id_worlds::creator_org_views::{
    Grouping, IndexSource, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, UNTAGGED_GROUP,
    ViewRequest, ViewUnavailable, check_schema_version,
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

fn author_hex(seed: u8) -> String {
    format!("{seed:02x}").repeat(32)
}

fn make_world(world_id: &str, journal_bytes: u64, last_activity_ms: Option<u64>) -> WorldEntry {
    WorldEntry {
        world_id: world_id.to_owned(),
        journal_bytes,
        journal_entries: 3,
        journal_version: 1,
        torn_tail: false,
        installs: 1,
        active_module: None,
        last_activity_ms,
    }
}

fn make_program(
    author: &str,
    world_id: &str,
    name: &str,
    version: u64,
    hash_seed: u8,
    state: ProgramPublishState,
    tags: Vec<String>,
) -> ProgramEntry {
    ProgramEntry {
        world_id: world_id.to_owned(),
        program: ProgramIdentity {
            author: author.to_owned(),
            name: name.to_owned(),
            version,
            content_hash: format!("{hash_seed:02x}").repeat(32),
        },
        state,
        description: Some(format!("desc-{name}")),
        tags,
        installed: true,
        active: version == 1,
    }
}

fn arb_publish_state() -> impl Strategy<Value = ProgramPublishState> {
    prop_oneof![
        Just(ProgramPublishState::Draft),
        Just(ProgramPublishState::Published),
        Just(ProgramPublishState::Delisted),
    ]
}

fn arb_grouping() -> impl Strategy<Value = Grouping> {
    prop_oneof![
        Just(Grouping::World),
        Just(Grouping::State),
        Just(Grouping::Tag),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `AuthorIndex` JSON round-trips cleanly, `fresh_or_rebuild` accurately
    /// classifies fresh vs. stale/missing/unreadable/other-author snapshots, and
    /// `OrganizationView::build` surfaces matching `IndexSource` metadata and
    /// schema version checks.
    #[test]
    fn author_index_fresh_or_rebuild_and_org_view_schema_invariants(
        author_seed in 1u8..250,
        bytes_a in 64u64..10_000,
        bytes_b in 64u64..10_000,
        delta_a in 0u64..512,
        include_c in any::<bool>(),
        drop_b in any::<bool>(),
        now_ms in 100_000u64..5_000_000,
    ) {
        let author = author_hex(author_seed);
        let other_author = author_hex(author_seed.wrapping_add(1));

        let stored_index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms: now_ms,
            worlds: vec![
                make_world("world-a", bytes_a, Some(now_ms)),
                make_world("world-b", bytes_b, Some(now_ms.saturating_sub(10))),
            ],
            programs: vec![make_program(
                &author,
                "world-a",
                "alpha",
                1,
                11,
                ProgramPublishState::Published,
                vec!["sim".to_owned()],
            )],
        };

        let json = stored_index
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json failed: {e}")))?;
        let parsed = AuthorIndex::from_json(&json)
            .ok_or_else(|| TestCaseError::fail("from_json returned None on valid JSON"))?;
        prop_assert_eq!(parsed, stored_index.clone());

        // Missing & unreadable triggers must rebuild with exact RebuildReason.
        let (_, missing_status) = fresh_or_rebuild::<&str>(None, &author, &BTreeMap::new(), || {
            Ok(stored_index.clone())
        })
        .map_err(|e| TestCaseError::fail(format!("missing rebuild failed: {e}")))?;
        prop_assert_eq!(missing_status, IndexStatus::Rebuilt(RebuildReason::Missing));

        let (_, unreadable_status) =
            fresh_or_rebuild::<&str>(Some("{not-valid-json"), &author, &BTreeMap::new(), || {
                Ok(stored_index.clone())
            })
            .map_err(|e| TestCaseError::fail(format!("unreadable rebuild failed: {e}")))?;
        prop_assert_eq!(
            unreadable_status,
            IndexStatus::Rebuilt(RebuildReason::Unreadable)
        );

        let (_, other_status) =
            fresh_or_rebuild::<&str>(Some(&json), &other_author, &BTreeMap::new(), || {
                Ok(stored_index.clone())
            })
            .map_err(|e| TestCaseError::fail(format!("other author rebuild failed: {e}")))?;
        prop_assert_eq!(
            other_status,
            IndexStatus::Rebuilt(RebuildReason::OtherAuthor)
        );

        // Live journal map: mutate bytes_a, optionally drop world-b or add world-c.
        let mut current = BTreeMap::new();
        current.insert("world-a".to_owned(), bytes_a.saturating_add(delta_a));
        if !drop_b {
            current.insert("world-b".to_owned(), bytes_b);
        }
        if include_c {
            current.insert("world-c".to_owned(), 256);
        }

        let expected_fresh = delta_a == 0 && !drop_b && !include_c;
        let (effective, status) =
            fresh_or_rebuild::<&str>(Some(&json), &author, &current, || Ok(stored_index.clone()))
                .map_err(|e| TestCaseError::fail(format!("fresh_or_rebuild failed: {e}")))?;

        let view = OrganizationView::build(&effective, &status, None, &ViewRequest::new(now_ms));
        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(
            view.schedule,
            Section::Unavailable {
                reason: ViewUnavailable::ScheduleNotLoaded,
                detail: ViewUnavailable::ScheduleNotLoaded.describe(),
            }
        );

        if expected_fresh {
            prop_assert_eq!(status, IndexStatus::Fresh);
            prop_assert_eq!(view.index.source, IndexSource::Fresh);
        } else {
            prop_assert!(matches!(status, IndexStatus::Rebuilt(RebuildReason::Stale(_))), "expected IndexStatus::Rebuilt");
            match &view.index.source {
                IndexSource::Rebuilt {
                    reason,
                    changed,
                    added,
                    removed,
                } => {
                    prop_assert_eq!(*reason, "stale");
                    prop_assert_eq!(changed.contains(&"world-a".to_owned()), delta_a > 0);
                    prop_assert_eq!(added.contains(&"world-c".to_owned()), include_c);
                    prop_assert_eq!(removed.contains(&"world-b".to_owned()), drop_b);
                }
                IndexSource::Fresh => {
                    return Err(TestCaseError::fail("expected Rebuilt source for stale index"));
                }
            }
        }

        let view_json = view
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("view to_json failed: {e}")))?;
        let raw: serde_json::Value = serde_json::from_str(&view_json)
            .map_err(|e| TestCaseError::fail(format!("parse view json failed: {e}")))?;
        prop_assert_eq!(check_schema_version(&raw), Ok(ORG_VIEW_SCHEMA_VERSION));
        prop_assert!(!view.to_text().is_empty());
    }

    /// `AnnouncementLog` JSONL persistence preserves scheduled, cancelled,
    /// delivered, and `NoDelivery`-failed entries across `AnnouncementLog::load`,
    /// respects `ON_TIME_GRACE_MS` lateness classification, and projects cleanly
    /// into `OrganizationView::build` across every `Grouping` and `recent_limit`.
    #[test]
    fn announcement_log_persistence_grace_boundary_and_org_view_grouping(
        now_ms in 500_000u64..5_000_000,
        grace_delta in 0u64..=(ON_TIME_GRACE_MS * 2),
        recent_limit in 0usize..5,
        grouping in arb_grouping(),
        state_a in arb_publish_state(),
        state_b in arb_publish_state(),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let mut worlds = BTreeSet::new();
        worlds.insert("world-a".to_owned());
        worlds.insert("world-b".to_owned());
        let subjects = StaticPublished { worlds };

        let mut log = AnnouncementLog::new();
        let due_ms = now_ms.saturating_sub(grace_delta);
        let id_fire = log
            .schedule(
                AnnouncementSubject::World {
                    world_id: "world-a".to_owned(),
                },
                "release firing",
                due_ms,
                &subjects,
                due_ms.saturating_sub(1_000),
                Some(dir.path()),
            )
            .map_err(|e| TestCaseError::fail(format!("schedule fire failed: {e}")))?;

        let id_cancel = log
            .schedule(
                AnnouncementSubject::World {
                    world_id: "world-b".to_owned(),
                },
                "to cancel",
                now_ms.saturating_add(50_000),
                &subjects,
                now_ms,
                Some(dir.path()),
            )
            .map_err(|e| TestCaseError::fail(format!("schedule cancel failed: {e}")))?;
        log.cancel(&id_cancel, now_ms.saturating_add(1), Some(dir.path()))
            .map_err(|e| TestCaseError::fail(format!("cancel failed: {e}")))?;

        let id_future = log
            .schedule(
                AnnouncementSubject::World {
                    world_id: "world-a".to_owned(),
                },
                "future item",
                now_ms.saturating_add(90_000),
                &subjects,
                now_ms,
                Some(dir.path()),
            )
            .map_err(|e| TestCaseError::fail(format!("schedule future failed: {e}")))?;

        // First evaluate with NoDelivery: due entry records delivery failure without crashing.
        let mut no_deliv = NoDelivery;
        let fail_outcomes = log
            .evaluate(now_ms, &subjects, &mut no_deliv, Some(dir.path()))
            .map_err(|e| TestCaseError::fail(format!("NoDelivery evaluate failed: {e}")))?;
        prop_assert!(fail_outcomes.iter().any(|o| matches!(
            o,
            EvaluationOutcome::DeliveryFailed { id, .. } if id == &id_fire
        )), "expected EvaluationOutcome::DeliveryFailed");

        // Second evaluate with AcceptingDelivery retries and delivers the due item.
        let mut ok_deliv = AcceptingDelivery {
            delivered_ids: Vec::new(),
        };
        let eval_ms = now_ms;
        let ok_outcomes = log
            .evaluate(eval_ms, &subjects, &mut ok_deliv, Some(dir.path()))
            .map_err(|e| TestCaseError::fail(format!("AcceptingDelivery evaluate failed: {e}")))?;
        prop_assert!(ok_outcomes.iter().any(|o| matches!(
            o,
            EvaluationOutcome::Delivered { id, .. } if id == &id_fire
        )), "expected EvaluationOutcome::Delivered");

        // Reload from disk and verify exact state parity.
        let reloaded = AnnouncementLog::load(dir.path())
            .map_err(|e| TestCaseError::fail(format!("load failed: {e}")))?;
        prop_assert_eq!(reloaded.len(), log.len());
        prop_assert_eq!(reloaded.lines().len(), log.lines().len());

        let fired_entry = reloaded
            .get(&id_fire)
            .ok_or_else(|| TestCaseError::fail("reloaded missing fired entry"))?;
        prop_assert_eq!(fired_entry.state.is_late(), grace_delta > ON_TIME_GRACE_MS);
        prop_assert!(matches!(
            reloaded.get(&id_cancel).map(|e| &e.state),
            Some(AnnouncementState::Cancelled { .. })
        ), "expected Some");
        prop_assert!(matches!(
            reloaded.get(&id_future).map(|e| &e.state),
            Some(AnnouncementState::Scheduled)
        ), "expected Some");

        let author = author_hex(7);
        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms: now_ms,
            worlds: vec![
                make_world("world-a", 128, Some(now_ms)),
                make_world("world-b", 256, Some(now_ms.saturating_sub(50))),
            ],
            programs: vec![
                make_program(&author, "world-a", "p1", 1, 1, state_a, vec![]),
                make_program(
                    &author,
                    "world-b",
                    "p2",
                    1,
                    2,
                    state_b,
                    vec!["arcade".to_owned()],
                ),
            ],
        };

        let mut req = ViewRequest::new(now_ms);
        req.grouping = grouping;
        req.recent_limit = recent_limit;
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&reloaded), &req);

        let sched = view
            .schedule
            .value()
            .ok_or_else(|| TestCaseError::fail("expected loaded schedule section"))?;
        prop_assert_eq!(sched.upcoming.len(), 1);
        prop_assert_eq!(sched.overdue.len(), 0);
        prop_assert!(sched.recent.len() <= recent_limit);
        prop_assert_eq!(sched.recent.len(), 2usize.min(recent_limit));

        if grouping == Grouping::Tag {
            prop_assert!(view.groups.iter().any(|g| g.key == UNTAGGED_GROUP));
        }
    }

    /// `AuthorIndex::search` ordering and world-scoped filtering agree with
    /// `OrganizationView::build` totals and `by_world` grouping.
    #[test]
    fn author_index_search_order_and_world_filter_parity(
        activity_a in 1_000u64..100_000,
        activity_b in 1_000u64..100_000,
        filter_world_a in any::<bool>(),
    ) {
        let author = author_hex(42);
        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms: 200_000,
            worlds: vec![
                make_world("world-a", 100, Some(activity_a)),
                make_world("world-b", 200, Some(activity_b)),
            ],
            programs: vec![
                make_program(
                    &author,
                    "world-a",
                    "zeta",
                    1,
                    3,
                    ProgramPublishState::Published,
                    vec!["CoOp".to_owned()],
                ),
                make_program(
                    &author,
                    "world-b",
                    "alpha",
                    1,
                    4,
                    ProgramPublishState::Draft,
                    vec!["solo".to_owned()],
                ),
            ],
        };

        // RecentActivity order puts the more recently active world first when strictly greater.
        let recent = index.search(&IndexQuery {
            text: None,
            tag: None,
            state: None,
            world_id: None,
            order: IndexOrder::RecentActivity,
        });
        prop_assert_eq!(recent.len(), 2);
        if activity_a > activity_b {
            prop_assert_eq!(recent[0].world_id.as_str(), "world-a");
        } else if activity_b > activity_a {
            prop_assert_eq!(recent[0].world_id.as_str(), "world-b");
        }

        // Case-insensitive tag lookup matches "coop".
        let tagged = index.search(&IndexQuery {
            text: None,
            tag: Some("coop".to_owned()),
            state: None,
            world_id: None,
            order: IndexOrder::Name,
        });
        prop_assert_eq!(tagged.len(), 1);
        prop_assert_eq!(tagged[0].program.name.as_str(), "zeta");

        // World-filtered OrganizationView scopes worlds and totals identically.
        let mut req = ViewRequest::new(200_000);
        if filter_world_a {
            req.query.world_id = Some("world-a".to_owned());
        }
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);
        if filter_world_a {
            prop_assert_eq!(view.worlds.len(), 1);
            prop_assert_eq!(view.totals.programs, 1);
            prop_assert_eq!(view.totals.published, 1);
        } else {
            prop_assert_eq!(view.worlds.len(), 2);
            prop_assert_eq!(view.totals.programs, 2);
            prop_assert_eq!(index.by_world().len(), 2);
        }
    }
}
