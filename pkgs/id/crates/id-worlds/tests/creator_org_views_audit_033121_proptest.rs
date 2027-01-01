//! Additive property-based and boundary audit tests for
//! [`id_worlds::creator_org_views`] (Run 20261229-033121, Refs #20785).

use std::collections::BTreeMap;

use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementLog, AnnouncementSubject, NoDelivery,
    PublishedSubjects,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexQuery, IndexStatus, ProgramEntry, RebuildReason,
    Staleness, WorldEntry,
};
use id_worlds::creator_org_views::{
    DEFAULT_RECENT_LIMIT, Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, ScheduleSection,
    Section, UNTAGGED_GROUP, ViewRequest, ViewUnavailable, check_schema_version,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

const TEST_AUTHOR: &str = "11223344556677889900aabbccddeeff11223344556677889900aabbccddeeff";
const BASE_MS: u64 = 1_800_000_000_000;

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

fn make_world(world_id: &str, installs: u64, torn_tail: bool) -> WorldEntry {
    WorldEntry {
        world_id: world_id.to_owned(),
        journal_bytes: 128,
        journal_entries: 3,
        journal_version: 1,
        torn_tail,
        installs,
        active_module: None,
        last_activity_ms: Some(BASE_MS),
    }
}

fn make_identity(name: &str, version: u64) -> ProgramIdentity {
    let name_len = u64::try_from(name.len()).unwrap_or(0);
    ProgramIdentity {
        author: TEST_AUTHOR.to_owned(),
        name: name.to_owned(),
        version,
        content_hash: format!(
            "{:064x}",
            version.saturating_mul(37).saturating_add(name_len)
        ),
    }
}

fn make_program(
    world_id: &str,
    name: &str,
    version: u64,
    state: ProgramPublishState,
    tags: Vec<String>,
    installed: bool,
    active: bool,
) -> ProgramEntry {
    ProgramEntry {
        world_id: world_id.to_owned(),
        program: make_identity(name, version),
        state,
        description: Some(format!("{name} in {world_id}")),
        tags,
        installed,
        active,
    }
}

fn build_synthetic_index(
    world_count: usize,
    program_specs: &[(usize, u8, u64, bool, bool, bool, Vec<u8>)],
) -> AuthorIndex {
    let mut worlds = Vec::with_capacity(world_count);
    for idx in 0..world_count {
        worlds.push(make_world(
            &format!("world-{idx}"),
            u64::try_from(idx).unwrap_or(0),
            idx % 2 == 1,
        ));
    }

    let tag_vocab = ["arcade", "puzzle", "social", "story", "utility"];
    let mut programs = Vec::with_capacity(program_specs.len());
    for &(w_idx, name_idx, version, is_pub, installed, active, ref tag_indices) in program_specs {
        let wid = format!("world-{}", w_idx % world_count);
        let name = format!("prog-{name_idx}");
        let state = if is_pub {
            ProgramPublishState::Published
        } else {
            ProgramPublishState::Draft
        };
        let mut seen = std::collections::BTreeSet::new();
        let mut tags = Vec::new();
        for &t in tag_indices {
            let label = tag_vocab[usize::from(t) % tag_vocab.len()];
            if seen.insert(label) {
                tags.push(label.to_owned());
            }
        }
        programs.push(make_program(
            &wid, &name, version, state, tags, installed, active,
        ));
    }

    AuthorIndex {
        schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
        author: TEST_AUTHOR.to_owned(),
        built_at_ms: BASE_MS.saturating_sub(1_000),
        worlds,
        programs,
    }
}

proptest! {
    #[test]
    fn prop_check_schema_version_accepts_current_with_extras_and_rejects_others(
        other_ver in any::<u64>().prop_filter("not current version", |&v| v != u64::from(ORG_VIEW_SCHEMA_VERSION)),
        extra_key in "[a-z]{3,10}",
        extra_val in any::<i64>(),
    ) {
        let mut valid = serde_json::json!({
            "schema_version": ORG_VIEW_SCHEMA_VERSION,
        });
        if let Some(obj) = valid.as_object_mut() {
            obj.insert(format!("extra_{extra_key}"), serde_json::json!(extra_val));
        }
        prop_assert_eq!(check_schema_version(&valid), Ok(ORG_VIEW_SCHEMA_VERSION));

        let wrong = serde_json::json!({ "schema_version": other_ver });
        prop_assert_eq!(check_schema_version(&wrong), Err(Some(other_ver)));

        let missing = serde_json::json!({ "author": TEST_AUTHOR });
        prop_assert_eq!(check_schema_version(&missing), Err(None));

        let string_ver = serde_json::json!({ "schema_version": "1" });
        prop_assert_eq!(check_schema_version(&string_ver), Err(None));
    }

    #[test]
    fn prop_section_serialization_shape_and_value_accessor(
        omitted in 0u64..100,
        late in 0u64..100,
    ) {
        let schedule = ScheduleSection {
            recent_omitted: omitted,
            fired_late: late,
            ..ScheduleSection::default()
        };
        let known = Section::Known(schedule.clone());
        prop_assert_eq!(known.value(), Some(&schedule));

        let Ok(known_val) = serde_json::to_value(&known) else {
            return Err(TestCaseError::fail("Section::Known serialization failed"));
        };
        let Some(known_obj) = known_val.as_object() else {
            return Err(TestCaseError::fail("Section::Known not serialized as object"));
        };
        prop_assert_eq!(known_obj.len(), 1);
        prop_assert!(known_obj.contains_key("value"));

        let unavail: Section<ScheduleSection> =
            Section::Unavailable(ViewUnavailable::ScheduleNotLoaded);
        prop_assert_eq!(unavail.value(), None);

        let Ok(unavail_val) = serde_json::to_value(&unavail) else {
            return Err(TestCaseError::fail("Section::Unavailable serialization failed"));
        };
        let Some(unavail_obj) = unavail_val.as_object() else {
            return Err(TestCaseError::fail("Section::Unavailable not serialized as object"));
        };
        prop_assert_eq!(unavail_obj.len(), 2);
        prop_assert_eq!(unavail_obj.get("value"), Some(&serde_json::Value::Null));
        prop_assert_eq!(
            unavail_obj.get("reason").and_then(serde_json::Value::as_str),
            Some("schedule_not_loaded")
        );
    }

    #[test]
    fn prop_index_source_serialization_and_text_description(
        changed_n in 0usize..4,
        added_n in 0usize..4,
        removed_n in 0usize..4,
    ) {
        let index = build_synthetic_index(1, &[]);
        let req = ViewRequest::new(BASE_MS);

        let cases = [
            (IndexStatus::Fresh, "fresh", None),
            (IndexStatus::Rebuilt(RebuildReason::Missing), "rebuilt", Some("missing")),
            (IndexStatus::Rebuilt(RebuildReason::Unreadable), "rebuilt", Some("unreadable")),
            (IndexStatus::Rebuilt(RebuildReason::OtherAuthor), "rebuilt", Some("other_author")),
        ];
        for (status, expected_status, expected_reason) in cases {
            let view = OrganizationView::build(&index, &status, None, &req);
            let Ok(json_str) = view.to_json() else {
                return Err(TestCaseError::fail("OrganizationView::to_json failed"));
            };
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&json_str) else {
                return Err(TestCaseError::fail("JSON parse failed"));
            };
            prop_assert_eq!(check_schema_version(&val), Ok(ORG_VIEW_SCHEMA_VERSION));
            prop_assert_eq!(val["index"]["source"]["status"].as_str(), Some(expected_status));
            prop_assert_eq!(val["index"]["source"]["reason"].as_str(), expected_reason);
        }

        let staleness = Staleness {
            changed: (0..changed_n).map(|i| format!("c-{i}")).collect(),
            added: (0..added_n).map(|i| format!("a-{i}")).collect(),
            removed: (0..removed_n).map(|i| format!("r-{i}")).collect(),
        };
        let stale_view = OrganizationView::build(
            &index,
            &IndexStatus::Rebuilt(RebuildReason::Stale(staleness)),
            None,
            &req,
        );
        let Ok(stale_json) = stale_view.to_json() else {
            return Err(TestCaseError::fail("stale to_json failed"));
        };
        let Ok(stale_val) = serde_json::from_str::<serde_json::Value>(&stale_json) else {
            return Err(TestCaseError::fail("stale JSON parse failed"));
        };
        let src = &stale_val["index"]["source"];
        prop_assert_eq!(src["status"].as_str(), Some("rebuilt"));
        prop_assert_eq!(src["reason"].as_str(), Some("stale"));
        prop_assert_eq!(src.get("changed").is_some(), changed_n > 0);
        prop_assert_eq!(src.get("added").is_some(), added_n > 0);
        prop_assert_eq!(src.get("removed").is_some(), removed_n > 0);

        let text = stale_view.to_text();
        let expected_fragment = format!(
            "stale: {changed_n} changed, {added_n} added, {removed_n} removed"
        );
        prop_assert!(text.contains(&expected_fragment));
    }

    #[test]
    fn prop_totals_world_conservation_and_grouping_invariants(
        world_count in 1usize..5,
        specs in prop::collection::vec(
            (
                0usize..8,
                0u8..12,
                1u64..8,
                any::<bool>(),
                any::<bool>(),
                any::<bool>(),
                prop::collection::vec(0u8..5, 0..4),
            ),
            0..14,
        ),
    ) {
        let index = build_synthetic_index(world_count, &specs);

        for grouping in [Grouping::World, Grouping::State, Grouping::Tag] {
            let mut req = ViewRequest::new(BASE_MS);
            req.grouping = grouping;
            let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);

            prop_assert_eq!(view.totals.programs, view.totals.drafts + view.totals.published);
            prop_assert!(view.totals.installed <= view.totals.programs);
            prop_assert!(view.totals.active <= view.totals.programs);
            prop_assert_eq!(
                view.totals.worlds,
                u64::try_from(view.worlds.len()).unwrap_or(u64::MAX)
            );

            let world_progs: u64 = view.worlds.iter().map(|w| w.programs).sum();
            let world_drafts: u64 = view.worlds.iter().map(|w| w.drafts).sum();
            let world_pubs: u64 = view.worlds.iter().map(|w| w.published).sum();
            prop_assert_eq!(world_progs, view.totals.programs);
            prop_assert_eq!(world_drafts, view.totals.drafts);
            prop_assert_eq!(world_pubs, view.totals.published);

            let grouped_count: u64 = view
                .groups
                .iter()
                .map(|g| u64::try_from(g.programs.len()).unwrap_or(u64::MAX))
                .sum();

            match grouping {
                Grouping::World | Grouping::State => {
                    prop_assert_eq!(grouped_count, view.totals.programs);
                }
                Grouping::Tag => {
                    if let Some(pos) = view.groups.iter().position(|g| g.key == UNTAGGED_GROUP) {
                        prop_assert_eq!(pos + 1, view.groups.len());
                    }
                    let named_keys: Vec<&str> = view
                        .groups
                        .iter()
                        .filter(|g| g.key != UNTAGGED_GROUP)
                        .map(|g| g.key.as_str())
                        .collect();
                    let mut sorted_keys = named_keys.clone();
                    sorted_keys.sort_unstable();
                    prop_assert_eq!(named_keys, sorted_keys);
                }
            }
        }
    }

    #[test]
    fn prop_world_filter_scopes_worlds_groups_and_schedule(
        world_count in 2usize..5,
        target_idx in 0usize..5,
        specs in prop::collection::vec(
            (
                0usize..8,
                0u8..8,
                1u64..5,
                any::<bool>(),
                any::<bool>(),
                any::<bool>(),
                prop::collection::vec(0u8..4, 0..3),
            ),
            1..10,
        ),
    ) {
        let index = build_synthetic_index(world_count, &specs);
        let target_world = format!("world-{}", target_idx % world_count);

        let mut log = AnnouncementLog::new();
        for w in 0..world_count {
            let wid = format!("world-{w}");
            let due = BASE_MS.saturating_add(u64::try_from(w + 1).unwrap_or(1).saturating_mul(60_000));
            if log
                .schedule(
                    AnnouncementSubject::World { world_id: wid },
                    "notice",
                    due,
                    &AllPublished,
                    BASE_MS,
                    None,
                )
                .is_err()
            {
                return Err(TestCaseError::fail("schedule failed"));
            }
        }

        let req = ViewRequest {
            query: IndexQuery {
                world_id: Some(target_world.clone()),
                ..IndexQuery::default()
            },
            grouping: Grouping::Tag,
            now_ms: BASE_MS,
            recent_limit: DEFAULT_RECENT_LIMIT,
        };
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &req);

        prop_assert_eq!(view.worlds.len(), 1);
        prop_assert_eq!(&view.worlds[0].world_id, &target_world);
        for g in &view.groups {
            for p in &g.programs {
                prop_assert_eq!(&p.world_id, &target_world);
            }
        }
        let Some(sched) = view.announcements.value() else {
            return Err(TestCaseError::fail("expected known schedule section"));
        };
        for row in sched
            .upcoming
            .iter()
            .chain(sched.overdue.iter())
            .chain(sched.delivery_pending.iter())
            .chain(sched.recent.iter())
        {
            prop_assert_eq!(&row.subject.world_id, &target_world);
        }
        prop_assert_eq!(sched.upcoming.len(), 1);
        prop_assert_eq!(view.worlds[0].pending_announcements, 1);
    }

    #[test]
    fn prop_schedule_due_boundary_and_recent_limit_accounting(
        offsets_secs in prop::collection::vec(1u64..600, 1..8),
        cancel_mask in prop::collection::vec(any::<bool>(), 1..8),
        view_offset_secs in 0u64..700,
        recent_limit in 0usize..5,
    ) {
        let index = build_synthetic_index(1, &[]);
        let mut log = AnnouncementLog::new();

        let count = offsets_secs.len().min(cancel_mask.len());
        let mut expected_cancelled = 0usize;
        for idx in 0..count {
            let due_ms = BASE_MS.saturating_add(offsets_secs[idx].saturating_mul(1_000));
            let Ok(id) = log.schedule(
                AnnouncementSubject::World {
                    world_id: "world-0".to_owned(),
                },
                &format!("msg-{idx}"),
                due_ms,
                &AllPublished,
                BASE_MS,
                None,
            ) else {
                return Err(TestCaseError::fail("schedule failed"));
            };
            if cancel_mask[idx] {
                let cancel_at = BASE_MS.saturating_add(u64::try_from(idx + 1).unwrap_or(1));
                if log.cancel(&id, cancel_at, None).is_err() {
                    return Err(TestCaseError::fail("cancel failed"));
                }
                expected_cancelled += 1;
            }
        }

        let now_ms = BASE_MS.saturating_add(view_offset_secs.saturating_mul(1_000));
        let req = ViewRequest {
            query: IndexQuery::default(),
            grouping: Grouping::World,
            now_ms,
            recent_limit,
        };
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &req);
        let Some(sched) = view.announcements.value() else {
            return Err(TestCaseError::fail("expected known schedule"));
        };

        // Exact boundary: upcoming has due_at_ms >= now_ms; overdue has due_at_ms < now_ms.
        for row in &sched.upcoming {
            prop_assert!(row.due_at_ms >= now_ms);
            prop_assert_eq!(row.state, "scheduled");
        }
        for row in &sched.overdue {
            prop_assert!(row.due_at_ms < now_ms);
            prop_assert_eq!(row.state, "scheduled");
        }

        let total_pending = sched.upcoming.len() + sched.overdue.len();
        prop_assert_eq!(total_pending + expected_cancelled, count);
        prop_assert_eq!(
            view.worlds[0].pending_announcements,
            u64::try_from(total_pending).unwrap_or(u64::MAX)
        );

        prop_assert!(sched.recent.len() <= recent_limit);
        let recent_total = u64::try_from(sched.recent.len())
            .unwrap_or(u64::MAX)
            .saturating_add(sched.recent_omitted);
        prop_assert_eq!(recent_total, u64::try_from(expected_cancelled).unwrap_or(u64::MAX));

        // Verify descending order of `recent` by last_moved_ms (at_ms for cancelled).
        for pair in sched.recent.windows(2) {
            let a_t = pair[0].delivered_at_ms.or(pair[0].at_ms).unwrap_or(pair[0].due_at_ms);
            let b_t = pair[1].delivered_at_ms.or(pair[1].at_ms).unwrap_or(pair[1].due_at_ms);
            prop_assert!(a_t > b_t || (a_t == b_t && pair[0].id <= pair[1].id));
        }
    }

    #[test]
    fn prop_build_to_json_and_to_text_are_deterministic(
        now_ms in BASE_MS..BASE_MS.saturating_add(1_000_000),
    ) {
        let index = build_synthetic_index(2, &[(0, 1, 1, true, true, false, vec![0, 2])]);
        let req = ViewRequest::new(now_ms);
        let v1 = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);
        let v2 = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);

        prop_assert_eq!(&v1, &v2);
        let Ok(j1) = v1.to_json() else {
            return Err(TestCaseError::fail("to_json 1 failed"));
        };
        let Ok(j2) = v2.to_json() else {
            return Err(TestCaseError::fail("to_json 2 failed"));
        };
        prop_assert_eq!(j1, j2);

        let t1 = v1.to_text();
        let t2 = v2.to_text();
        prop_assert_eq!(&t1, &t2);
        prop_assert!(t1.contains("unavailable: the announcement schedule was not loaded"));
    }
}

#[test]
fn edge_case_recent_limit_zero_and_delivery_pending_transition() -> anyhow::Result<()> {
    let index = build_synthetic_index(1, &[]);
    let mut log = AnnouncementLog::new();
    let _id1 = log.schedule(
        AnnouncementSubject::World {
            world_id: "world-0".to_owned(),
        },
        "first",
        BASE_MS + 1_000,
        &AllPublished,
        BASE_MS,
        None,
    )?;
    let id2 = log.schedule(
        AnnouncementSubject::World {
            world_id: "world-0".to_owned(),
        },
        "second",
        BASE_MS + 2_000,
        &AllPublished,
        BASE_MS,
        None,
    )?;
    log.cancel(&id2, BASE_MS + 500, None)?;

    // Fire first announcement with NoDelivery -> lands in delivery_pending.
    log.evaluate(BASE_MS + 1_500, &AllPublished, &mut NoDelivery, None)?;
    let req_zero = ViewRequest {
        query: IndexQuery::default(),
        grouping: Grouping::World,
        now_ms: BASE_MS + 1_500,
        recent_limit: 0,
    };
    let view = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &req_zero);
    let sched = view
        .announcements
        .value()
        .ok_or_else(|| anyhow::anyhow!("expected known schedule"))?;
    assert_eq!(sched.delivery_pending.len(), 1);
    assert_eq!(sched.delivery_pending[0].state, "fired");
    assert!(sched.recent.is_empty());
    assert_eq!(sched.recent_omitted, 1);

    // Deliver the pending announcement -> moves into finished (omitted because recent_limit == 0).
    log.evaluate(BASE_MS + 2_500, &AllPublished, &mut AcceptAll, None)?;
    let view_after = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &req_zero);
    let sched_after = view_after
        .announcements
        .value()
        .ok_or_else(|| anyhow::anyhow!("expected known schedule after delivery"))?;
    assert!(sched_after.delivery_pending.is_empty());
    assert!(sched_after.recent.is_empty());
    assert_eq!(sched_after.recent_omitted, 2);
    let text = view_after.to_text();
    assert!(text.contains("2 older finished announcement(s) not shown"));
    Ok(())
}

#[test]
fn edge_case_duplicate_tags_and_unindexed_world_announcement() -> anyhow::Result<()> {
    let mut index = build_synthetic_index(1, &[]);
    index.programs.push(make_program(
        "world-0",
        "dup-tag-prog",
        1,
        ProgramPublishState::Published,
        vec!["arcade".to_owned(), "arcade".to_owned()],
        false,
        false,
    ));

    let mut log = AnnouncementLog::new();
    let _orphan = log.schedule(
        AnnouncementSubject::World {
            world_id: "unindexed-world".to_owned(),
        },
        "orphan notice",
        BASE_MS + 5_000,
        &AllPublished,
        BASE_MS,
        None,
    )?;

    let mut req = ViewRequest::new(BASE_MS);
    req.grouping = Grouping::Tag;
    let view = OrganizationView::build(&index, &IndexStatus::Fresh, Some(&log), &req);

    // Current behavior: duplicate tags in ProgramEntry::tags emit duplicate rows in the tag group
    // (documented in PROPOSED_ISSUES.md).
    let by_key: BTreeMap<&str, usize> = view
        .groups
        .iter()
        .map(|g| (g.key.as_str(), g.programs.len()))
        .collect();
    assert_eq!(by_key.get("arcade"), Some(&2));

    // Announcement for an unindexed world is retained in the schedule while `worlds` only lists
    // worlds present in `AuthorIndex::worlds`.
    let sched = view
        .announcements
        .value()
        .ok_or_else(|| anyhow::anyhow!("expected known schedule"))?;
    assert_eq!(sched.upcoming.len(), 1);
    assert_eq!(sched.upcoming[0].subject.world_id, "unindexed-world");
    assert_eq!(view.worlds.len(), 1);
    assert_eq!(view.worlds[0].pending_announcements, 0);
    Ok(())
}
