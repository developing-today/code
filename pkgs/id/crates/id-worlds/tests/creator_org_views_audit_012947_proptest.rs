//! Property-based audit tests for `id_worlds::creator_org_views`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/creator_org_views.rs`.
//! Run: `gemini-id-worlds-audit-20261230-012947` (Refs #20785).

use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexOrder, IndexQuery, IndexStatus, ProgramEntry,
    RebuildReason, WorldEntry,
};
use id_worlds::creator_org_views::{
    Grouping, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, UNTAGGED_GROUP, ViewRequest,
    ViewUnavailable, check_schema_version,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use proptest::prelude::*;
use serde_json::json;

const TEST_AUTHOR: &str = "11223344556677889900aabbccddeeff11223344556677889900aabbccddeeff";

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

type ProgramSpecTuple = (String, u64, ProgramPublishState, Vec<String>, bool, bool);

fn program_spec_strategy() -> impl Strategy<Value = ProgramSpecTuple> {
    (
        world_id_strategy(),
        1u64..=20u64,
        state_strategy(),
        prop::collection::vec(tag_strategy(), 0..=3),
        any::<bool>(),
        any::<bool>(),
    )
}

fn make_index(built_at_ms: u64, specs: Vec<ProgramSpecTuple>) -> AuthorIndex {
    let world_ids = ["alpha-world", "beta-world", "gamma-world"];
    let worlds = world_ids
        .iter()
        .enumerate()
        .map(|(i, wid)| {
            let idx_u64 = u64::try_from(i).unwrap_or(0);
            WorldEntry {
                world_id: (*wid).to_owned(),
                journal_bytes: 128u64.saturating_add(idx_u64.saturating_mul(32)),
                journal_entries: 4u64.saturating_add(idx_u64),
                journal_version: 12,
                torn_tail: i == 2,
                installs: idx_u64,
                active_module: None,
                last_activity_ms: if i == 0 {
                    None
                } else {
                    Some(built_at_ms.saturating_sub(idx_u64.saturating_mul(1_000)))
                },
            }
        })
        .collect();

    let programs = specs
        .into_iter()
        .enumerate()
        .map(
            |(idx, (world_id, version, state, mut tags, installed, active))| {
                tags.sort();
                tags.dedup();
                let idx_u64 = u64::try_from(idx).unwrap_or(0);
                let content_hash =
                    format!("{:064x}", idx_u64.wrapping_mul(997).wrapping_add(version));
                ProgramEntry {
                    world_id,
                    program: ProgramIdentity {
                        author: TEST_AUTHOR.to_owned(),
                        name: format!("prog-{idx}"),
                        version,
                        content_hash,
                    },
                    state,
                    description: Some(format!("desc-{idx}")),
                    tags,
                    installed: installed || active,
                    active,
                }
            },
        )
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_organization_view_json_schema_version_and_text_render_invariants(
        built_at_ms in 10_000u64..=1_000_000u64,
        now_ms in 10_000u64..=1_000_000u64,
        grouping in grouping_strategy(),
        order in order_strategy(),
        specs in prop::collection::vec(program_spec_strategy(), 0..=12),
    ) {
        let index = make_index(built_at_ms, specs);
        let mut request = ViewRequest::new(now_ms);
        request.grouping = grouping;
        request.query = IndexQuery {
            order,
            ..IndexQuery::default()
        };

        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &request);
        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(view.generated_at_ms, now_ms);
        prop_assert_eq!(view.grouping, grouping);
        prop_assert_eq!(
            &view.announcements,
            &Section::Unavailable(ViewUnavailable::ScheduleNotLoaded)
        );
        prop_assert!(view.announcements.value().is_none());

        let Ok(json_str) = view.to_json() else {
            return Err(TestCaseError::fail("OrganizationView::to_json failed"));
        };
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&json_str) else {
            return Err(TestCaseError::fail("OrganizationView JSON failed to parse"));
        };
        prop_assert_eq!(check_schema_version(&parsed), Ok(ORG_VIEW_SCHEMA_VERSION));

        let text = view.to_text();
        prop_assert!(!text.is_empty());
        prop_assert!(text.contains(ViewUnavailable::ScheduleNotLoaded.describe()));
    }

    #[test]
    fn prop_tag_grouping_places_untagged_last_and_preserves_multi_tag_counts(
        built_at_ms in 10_000u64..=1_000_000u64,
        now_ms in 10_000u64..=1_000_000u64,
        specs in prop::collection::vec(program_spec_strategy(), 1..=14),
    ) {
        let index = make_index(built_at_ms, specs);
        let mut request = ViewRequest::new(now_ms);
        request.grouping = Grouping::Tag;

        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &request);

        let has_untagged = index.programs.iter().any(|p| p.tags.is_empty());
        if has_untagged {
            prop_assert_eq!(
                view.groups.last().map(|g| g.key.as_str()),
                Some(UNTAGGED_GROUP)
            );
        } else {
            prop_assert!(!view.groups.iter().any(|g| g.key == UNTAGGED_GROUP));
        }

        // All named tag groups before UNTAGGED_GROUP are strictly sorted ascending.
        let named_keys: Vec<&str> = view
            .groups
            .iter()
            .filter(|g| g.key != UNTAGGED_GROUP)
            .map(|g| g.key.as_str())
            .collect();
        for pair in named_keys.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Row count across groups equals sum of max(1, tags.len()); totals.programs is deduplicated.
        let expected_group_rows: usize = index
            .programs
            .iter()
            .map(|p| p.tags.len().max(1))
            .sum();
        let actual_group_rows: usize = view.groups.iter().map(|g| g.programs.len()).sum();
        prop_assert_eq!(actual_group_rows, expected_group_rows);
        prop_assert_eq!(
            view.totals.programs,
            u64::try_from(index.programs.len()).unwrap_or(0)
        );
    }

    #[test]
    fn prop_world_filter_scopes_worlds_totals_and_groups_consistently(
        built_at_ms in 10_000u64..=1_000_000u64,
        now_ms in 10_000u64..=1_000_000u64,
        target_world in world_id_strategy(),
        grouping in grouping_strategy(),
        specs in prop::collection::vec(program_spec_strategy(), 0..=14),
    ) {
        let index = make_index(built_at_ms, specs);
        let mut request = ViewRequest::new(now_ms);
        request.grouping = grouping;
        request.query.world_id = Some(target_world.clone());

        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &request);

        prop_assert_eq!(view.worlds.len(), 1);
        prop_assert_eq!(view.worlds[0].world_id.as_str(), target_world.as_str());
        prop_assert_eq!(view.totals.worlds, 1);

        for group in &view.groups {
            for row in &group.programs {
                prop_assert_eq!(row.world_id.as_str(), target_world.as_str());
            }
        }

        prop_assert_eq!(
            view.totals.drafts.saturating_add(view.totals.published),
            view.totals.programs
        );
        prop_assert!(view.totals.active <= view.totals.installed);
        prop_assert!(view.totals.installed <= view.totals.programs);
    }

    #[test]
    fn prop_check_schema_version_rejects_mismatched_and_non_numeric_values(
        wrong_version in any::<u64>().prop_filter(
            "must differ from ORG_VIEW_SCHEMA_VERSION",
            |v| *v != u64::from(ORG_VIEW_SCHEMA_VERSION),
        ),
        bad_str in "[a-z]{1,12}",
    ) {
        let wrong_num = json!({ "schema_version": wrong_version });
        prop_assert_eq!(check_schema_version(&wrong_num), Err(Some(wrong_version)));

        let str_val = json!({ "schema_version": bad_str });
        prop_assert_eq!(check_schema_version(&str_val), Err(None));

        let missing_val = json!({ "other": 1 });
        prop_assert_eq!(check_schema_version(&missing_val), Err(None));

        let ok_val = json!({ "schema_version": ORG_VIEW_SCHEMA_VERSION });
        prop_assert_eq!(check_schema_version(&ok_val), Ok(ORG_VIEW_SCHEMA_VERSION));
    }
}

#[test]
fn empty_index_with_rebuilt_status_produces_valid_json_and_text() {
    let empty_index = AuthorIndex {
        schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
        author: TEST_AUTHOR.to_owned(),
        built_at_ms: 42_000,
        worlds: Vec::new(),
        programs: Vec::new(),
    };
    let request = ViewRequest::new(50_000);
    let view = OrganizationView::build(
        &empty_index,
        &IndexStatus::Rebuilt(RebuildReason::Missing),
        None,
        &request,
    );

    assert_eq!(view.totals.worlds, 0);
    assert_eq!(view.totals.programs, 0);
    assert!(view.groups.is_empty());
    assert!(view.worlds.is_empty());

    if let Ok(json_str) = view.to_json()
        && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&json_str)
    {
        assert_eq!(check_schema_version(&parsed), Ok(ORG_VIEW_SCHEMA_VERSION));
    }
    assert!(!view.to_text().is_empty());
}

#[test]
fn state_grouping_orders_drafts_before_published() {
    let specs = vec![
        (
            "alpha-world".to_owned(),
            1,
            ProgramPublishState::Published,
            vec!["arcade".to_owned()],
            true,
            true,
        ),
        (
            "beta-world".to_owned(),
            2,
            ProgramPublishState::Draft,
            Vec::new(),
            false,
            false,
        ),
    ];
    let index = make_index(100_000, specs);
    let mut request = ViewRequest::new(100_000);
    request.grouping = Grouping::State;

    let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &request);
    assert_eq!(view.groups.len(), 2);
    assert_eq!(view.groups[0].key, "draft");
    assert_eq!(view.groups[1].key, "published");
    assert_eq!(view.totals.drafts, 1);
    assert_eq!(view.totals.published, 1);
    assert_eq!(view.totals.programs, 2);
}
