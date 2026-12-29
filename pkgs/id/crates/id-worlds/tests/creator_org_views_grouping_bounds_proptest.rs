//! Property-based tests for `id_worlds::creator_org_views` grouping, index
//! source, filter bounds, and schema-version invariants (Refs #20785).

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

const TEST_AUTHOR: &str = "11223344556677889900aabbccddeeff11223344556677889900aabbccddeeff";

fn world_id_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("alpha-world".to_owned()),
        Just("beta-world".to_owned()),
        Just("gamma-world".to_owned()),
    ]
}

fn named_tag_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("!priority".to_owned()),
        Just("arcade".to_owned()),
        Just("puzzle".to_owned()),
        Just("social".to_owned()),
        Just("~zzz-tail".to_owned()),
    ]
}

fn state_strategy() -> impl Strategy<Value = ProgramPublishState> {
    prop_oneof![
        Just(ProgramPublishState::Draft),
        Just(ProgramPublishState::Published),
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
    let idx_u64 = u64::try_from(idx).unwrap_or(0);
    let content_hash = format!("{:064x}", idx_u64.wrapping_mul(1_009).wrapping_add(version));
    ProgramEntry {
        world_id,
        program: ProgramIdentity {
            author: TEST_AUTHOR.to_owned(),
            name: format!("app-{idx}"),
            version,
            content_hash,
        },
        state,
        description: Some(format!("program description {idx}")),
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
        .map(|(i, wid)| {
            let i_u64 = u64::try_from(i).unwrap_or(0);
            WorldEntry {
                world_id: (*wid).to_owned(),
                journal_bytes: 256_u64.saturating_add(i_u64.saturating_mul(64)),
                journal_entries: 2_u64.saturating_add(i_u64),
                journal_version: 12,
                torn_tail: i == 2,
                installs: i_u64,
                active_module: None,
                last_activity_ms: if i == 0 {
                    None
                } else {
                    Some(built_at_ms.saturating_sub(i_u64.saturating_mul(500)))
                },
            }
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
    fn tag_grouping_places_untagged_last_and_sorts_named_tags(
        built_at_ms in 10_000_u64..1_000_000_u64,
        now_ms in 10_000_u64..1_000_000_u64,
        specs in prop::collection::vec(
            (
                world_id_strategy(),
                1_u64..10_u64,
                state_strategy(),
                prop::collection::vec(named_tag_strategy(), 0..4),
                any::<bool>(),
                any::<bool>(),
            ),
            1..16,
        ),
    ) {
        let index = make_index(built_at_ms, specs);
        let mut req = ViewRequest::new(now_ms);
        req.grouping = Grouping::Tag;

        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);

        let untagged_pos = view.groups.iter().position(|g| g.key == UNTAGGED_GROUP);
        let has_untagged = index.programs.iter().any(|p| p.tags.is_empty());
        prop_assert_eq!(untagged_pos.is_some(), has_untagged);
        if let Some(pos) = untagged_pos {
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

        let expected_memberships: usize = index
            .programs
            .iter()
            .map(|p| if p.tags.is_empty() { 1 } else { p.tags.len() })
            .sum();
        let actual_memberships: usize = view.groups.iter().map(|g| g.programs.len()).sum();
        prop_assert_eq!(actual_memberships, expected_memberships);
    }

    #[test]
    fn state_grouping_json_and_text_preserve_totals_and_schema(
        built_at_ms in 10_000_u64..1_000_000_u64,
        now_ms in 10_000_u64..1_000_000_u64,
        order in order_strategy(),
        specs in prop::collection::vec(
            (
                world_id_strategy(),
                1_u64..10_u64,
                state_strategy(),
                prop::collection::vec(named_tag_strategy(), 0..3),
                any::<bool>(),
                any::<bool>(),
            ),
            0..16,
        ),
    ) {
        let index = make_index(built_at_ms, specs);
        let req = ViewRequest {
            query: IndexQuery {
                order,
                ..IndexQuery::default()
            },
            grouping: Grouping::State,
            now_ms,
            recent_limit: 5,
        };

        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);
        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(
            view.totals.drafts.saturating_add(view.totals.published),
            view.totals.programs
        );
        prop_assert!(view.totals.active <= view.totals.installed);
        prop_assert!(view.totals.installed <= view.totals.programs);

        let group_keys: Vec<&str> = view.groups.iter().map(|g| g.key.as_str()).collect();
        for key in &group_keys {
            prop_assert!(*key == "draft" || *key == "published");
        }
        let mut sorted_state_keys = group_keys.clone();
        sorted_state_keys.sort_unstable();
        prop_assert_eq!(group_keys, sorted_state_keys);

        let grouped_total = u64::try_from(
            view.groups.iter().map(|g| g.programs.len()).sum::<usize>()
        ).unwrap_or(u64::MAX);
        prop_assert_eq!(grouped_total, view.totals.programs);

        prop_assert_eq!(
            view.announcements.clone(),
            Section::Unavailable(ViewUnavailable::ScheduleNotLoaded)
        );
        prop_assert!(view.announcements.value().is_none());

        let json_str = view
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        let parsed: serde_json::Value = serde_json::from_str(&json_str)
            .map_err(|err| TestCaseError::fail(format!("json parse failed: {err}")))?;
        prop_assert_eq!(check_schema_version(&parsed), Ok(ORG_VIEW_SCHEMA_VERSION));

        let text = view.to_text();
        prop_assert!(text.contains(&TEST_AUTHOR[..12]));
        prop_assert!(text.contains("Programs by state"));
        prop_assert!(text.contains("the announcement schedule was not loaded"));
    }

    #[test]
    fn index_source_variants_serialize_cleanly_and_omit_empty_staleness(
        built_at_ms in 1_000_u64..100_000_u64,
        now_ms in 1_000_u64..100_000_u64,
        variant_idx in 0_u8..5_u8,
        changed in prop::collection::vec(world_id_strategy(), 0..3),
        added in prop::collection::vec(world_id_strategy(), 0..3),
        removed in prop::collection::vec(world_id_strategy(), 0..3),
    ) {
        let index = make_index(built_at_ms, Vec::new());
        let status = match variant_idx {
            0 => IndexStatus::Fresh,
            1 => IndexStatus::Rebuilt(RebuildReason::Missing),
            2 => IndexStatus::Rebuilt(RebuildReason::Unreadable),
            3 => IndexStatus::Rebuilt(RebuildReason::OtherAuthor),
            _ => IndexStatus::Rebuilt(RebuildReason::Stale(Staleness {
                changed: changed.clone(),
                added: added.clone(),
                removed: removed.clone(),
            })),
        };

        let view = OrganizationView::build(&index, &status, None, &ViewRequest::new(now_ms));
        let json_str = view
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        let parsed: serde_json::Value = serde_json::from_str(&json_str)
            .map_err(|err| TestCaseError::fail(format!("json parse failed: {err}")))?;
        let source_obj = parsed
            .get("index")
            .and_then(|v| v.get("source"))
            .and_then(serde_json::Value::as_object);
        prop_assert!(source_obj.is_some());
        if let Some(obj) = source_obj {
            if variant_idx == 0 {
                prop_assert_eq!(obj.get("status").and_then(serde_json::Value::as_str), Some("fresh"));
            } else {
                prop_assert_eq!(obj.get("status").and_then(serde_json::Value::as_str), Some("rebuilt"));
                if variant_idx == 4 {
                    prop_assert_eq!(obj.contains_key("changed"), !changed.is_empty());
                    prop_assert_eq!(obj.contains_key("added"), !added.is_empty());
                    prop_assert_eq!(obj.contains_key("removed"), !removed.is_empty());
                } else {
                    prop_assert!(!obj.contains_key("changed"));
                    prop_assert!(!obj.contains_key("added"));
                    prop_assert!(!obj.contains_key("removed"));
                }
            }
        }
    }

    #[test]
    fn world_filter_bounds_worlds_and_programs_consistently(
        built_at_ms in 1_000_u64..100_000_u64,
        now_ms in 1_000_u64..100_000_u64,
        filter_world in prop_oneof![
            Just("alpha-world".to_owned()),
            Just("beta-world".to_owned()),
            Just("nonexistent-world".to_owned()),
        ],
        specs in prop::collection::vec(
            (
                world_id_strategy(),
                1_u64..8_u64,
                state_strategy(),
                prop::collection::vec(named_tag_strategy(), 0..2),
                any::<bool>(),
                any::<bool>(),
            ),
            0..14,
        ),
    ) {
        let index = make_index(built_at_ms, specs);
        let mut req = ViewRequest::new(now_ms);
        req.query.world_id = Some(filter_world.clone());

        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);
        for w in &view.worlds {
            prop_assert_eq!(&w.world_id, &filter_world);
        }
        for g in &view.groups {
            for p in &g.programs {
                prop_assert_eq!(&p.world_id, &filter_world);
            }
        }
        if filter_world == "nonexistent-world" {
            prop_assert!(view.worlds.is_empty());
            prop_assert_eq!(view.totals.worlds, 0);
            prop_assert_eq!(view.totals.programs, 0);
            prop_assert!(view.groups.is_empty());
        } else {
            prop_assert_eq!(view.worlds.len(), 1);
            prop_assert_eq!(view.totals.worlds, 1);
        }
    }

    #[test]
    fn check_schema_version_enforces_exact_major_version(
        other_version in any::<u64>().prop_filter("non-v1 version", |v| {
            *v != u64::from(ORG_VIEW_SCHEMA_VERSION)
        }),
        extra_key in "[a-z_]{1,12}",
    ) {
        let valid = serde_json::json!({
            "schema_version": ORG_VIEW_SCHEMA_VERSION,
            extra_key: "ignored_optional_field",
        });
        prop_assert_eq!(check_schema_version(&valid), Ok(ORG_VIEW_SCHEMA_VERSION));

        let wrong_ver = serde_json::json!({ "schema_version": other_version });
        prop_assert_eq!(check_schema_version(&wrong_ver), Err(Some(other_version)));

        let missing = serde_json::json!({ "author": TEST_AUTHOR });
        prop_assert_eq!(check_schema_version(&missing), Err(None));

        let non_numeric = serde_json::json!({ "schema_version": "1" });
        prop_assert_eq!(check_schema_version(&non_numeric), Err(None));
    }
}
