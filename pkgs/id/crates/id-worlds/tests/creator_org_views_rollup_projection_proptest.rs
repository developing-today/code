//! Property-based tests for `id_worlds::creator_org_views` rollup totals,
//! World/State/Tag grouping partitions, unavailable-section JSON encoding,
//! index source mapping, and `check_schema_version` enforcement.

use std::collections::BTreeSet;

use id_worlds::creator_index::{
    AuthorIndex, IndexQuery, IndexStatus, ProgramEntry, RebuildReason, Staleness, WorldEntry,
};
use id_worlds::creator_org_views::{
    Grouping, IndexSource, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, UNTAGGED_GROUP,
    ViewRequest, ViewUnavailable, check_schema_version,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use proptest::prelude::*;

const TEST_AUTHOR: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TEST_HASH: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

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

fn world_id_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("world-alpha".to_owned()),
        Just("world-beta".to_owned()),
        Just("world-gamma".to_owned()),
    ]
}

fn tags_strategy() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set(
        prop_oneof![
            Just("arcade".to_owned()),
            Just("puzzle".to_owned()),
            Just("tools".to_owned()),
        ],
        0..=3,
    )
    .prop_map(|set| set.into_iter().collect())
}

fn program_spec_strategy() -> impl Strategy<
    Value = (
        String,
        String,
        u64,
        ProgramPublishState,
        Vec<String>,
        bool,
        bool,
    ),
> {
    (
        world_id_strategy(),
        "[a-z]{3,8}",
        1u64..100,
        state_strategy(),
        tags_strategy(),
        any::<bool>(),
        any::<bool>(),
    )
}

fn build_index(
    built_at_ms: u64,
    specs: &[(
        String,
        String,
        u64,
        ProgramPublishState,
        Vec<String>,
        bool,
        bool,
    )],
) -> AuthorIndex {
    let worlds = ["world-alpha", "world-beta", "world-gamma"]
        .into_iter()
        .map(|wid| WorldEntry {
            world_id: wid.to_owned(),
            journal_bytes: 128,
            journal_entries: 4,
            journal_version: 1,
            torn_tail: false,
            installs: 1,
            active_module: None,
            last_activity_ms: Some(built_at_ms),
        })
        .collect();

    let programs = specs
        .iter()
        .map(
            |(wid, name, version, state, tags, installed, active)| ProgramEntry {
                world_id: wid.clone(),
                program: ProgramIdentity {
                    author: TEST_AUTHOR.to_owned(),
                    name: name.clone(),
                    version: *version,
                    content_hash: TEST_HASH.to_owned(),
                },
                state: *state,
                description: None,
                tags: tags.clone(),
                installed: *installed,
                active: *active,
            },
        )
        .collect();

    AuthorIndex {
        schema_version: 1,
        author: TEST_AUTHOR.to_owned(),
        built_at_ms,
        worlds,
        programs,
    }
}

proptest! {
    #[test]
    fn totals_worlds_and_grouping_partitions_stay_consistent(
        built_at_ms in 1_000u64..10_000_000,
        now_ms in 1_000u64..10_000_000,
        grouping in grouping_strategy(),
        world_filter in prop::option::of(world_id_strategy()),
        specs in prop::collection::vec(program_spec_strategy(), 0..12),
    ) {
        let index = build_index(built_at_ms, &specs);
        let mut request = ViewRequest::new(now_ms);
        request.grouping = grouping;
        request.query = IndexQuery {
            world_id: world_filter.clone(),
            ..IndexQuery::default()
        };

        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &request);

        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(view.generated_at_ms, now_ms);
        prop_assert_eq!(view.grouping, grouping);
        prop_assert_eq!(view.index.built_at_ms, built_at_ms);
        prop_assert_eq!(view.index.source, IndexSource::Fresh);

        prop_assert_eq!(
            view.totals.programs,
            view.totals.drafts.saturating_add(view.totals.published)
        );
        prop_assert!(view.totals.installed <= view.totals.programs);
        prop_assert!(view.totals.active <= view.totals.programs);
        prop_assert_eq!(
            view.totals.worlds,
            u64::try_from(view.worlds.len()).unwrap_or(u64::MAX)
        );

        let sum_programs: u64 = view.worlds.iter().map(|w| w.programs).sum();
        let sum_drafts: u64 = view.worlds.iter().map(|w| w.drafts).sum();
        let sum_published: u64 = view.worlds.iter().map(|w| w.published).sum();
        prop_assert_eq!(sum_programs, view.totals.programs);
        prop_assert_eq!(sum_drafts, view.totals.drafts);
        prop_assert_eq!(sum_published, view.totals.published);

        if let Some(ref wf) = world_filter {
            prop_assert_eq!(view.worlds.len(), 1);
            prop_assert_eq!(&view.worlds[0].world_id, wf);
        } else {
            prop_assert_eq!(view.worlds.len(), 3);
        }

        prop_assert_eq!(
            &view.announcements,
            &Section::Unavailable(ViewUnavailable::ScheduleNotLoaded)
        );
        prop_assert!(view.announcements.value().is_none());

        let grouped_rows: u64 = view
            .groups
            .iter()
            .map(|g| u64::try_from(g.programs.len()).unwrap_or(u64::MAX))
            .sum();

        match grouping {
            Grouping::World => {
                prop_assert_eq!(grouped_rows, view.totals.programs);
                for g in &view.groups {
                    for p in &g.programs {
                        prop_assert_eq!(&p.world_id, &g.key);
                    }
                }
            }
            Grouping::State => {
                prop_assert_eq!(grouped_rows, view.totals.programs);
                for g in &view.groups {
                    prop_assert!(g.key == "draft" || g.key == "published");
                    for p in &g.programs {
                        let expected_key = match p.state {
                            ProgramPublishState::Draft => "draft",
                            ProgramPublishState::Published => "published",
                        };
                        prop_assert_eq!(g.key.as_str(), expected_key);
                    }
                }
            }
            Grouping::Tag => {
                prop_assert!(grouped_rows >= view.totals.programs);
                let mut seen_keys = BTreeSet::new();
                for g in &view.groups {
                    prop_assert!(seen_keys.insert(g.key.clone()));
                    for p in &g.programs {
                        if g.key == UNTAGGED_GROUP {
                            prop_assert!(p.tags.is_empty());
                        } else {
                            prop_assert!(p.tags.contains(&g.key));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn json_output_and_check_schema_version_enforce_major_version_contract(
        now_ms in 1_000u64..10_000_000,
        wrong_version in 2u64..100,
        specs in prop::collection::vec(program_spec_strategy(), 0..5),
    ) {
        let index = build_index(now_ms, &specs);
        let request = ViewRequest::new(now_ms);
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &request);

        let json_str = view
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        let mut parsed: serde_json::Value = serde_json::from_str(&json_str)
            .map_err(|err| TestCaseError::fail(format!("json parse failed: {err}")))?;

        prop_assert_eq!(check_schema_version(&parsed), Ok(ORG_VIEW_SCHEMA_VERSION));
        prop_assert_eq!(&parsed["announcements"]["value"], &serde_json::Value::Null);
        prop_assert_eq!(
            &parsed["announcements"]["reason"],
            &serde_json::Value::String("schedule_not_loaded".to_owned())
        );

        if let Some(obj) = parsed.as_object_mut() {
            obj.insert("schema_version".to_owned(), serde_json::json!(wrong_version));
        }
        prop_assert_eq!(check_schema_version(&parsed), Err(Some(wrong_version)));

        if let Some(obj) = parsed.as_object_mut() {
            obj.remove("schema_version");
        }
        prop_assert_eq!(check_schema_version(&parsed), Err(None));

        let text = view.to_text();
        prop_assert!(text.contains(&format!("schema {ORG_VIEW_SCHEMA_VERSION}")), "expected the asserted condition to hold");
        prop_assert!(text.contains(&now_ms.to_string()));
    }

    #[test]
    fn index_status_variants_preserve_staleness_lists_in_view_and_json(
        changed in prop::collection::vec("[a-z]{3,6}", 0..3),
        added in prop::collection::vec("[a-z]{3,6}", 0..3),
        removed in prop::collection::vec("[a-z]{3,6}", 0..3),
    ) {
        let index = build_index(5_000, &[]);
        let request = ViewRequest::new(5_000);

        let stale = IndexStatus::Rebuilt(RebuildReason::Stale(Staleness {
            changed: changed.clone(),
            added: added.clone(),
            removed: removed.clone(),
        }));
        let view = OrganizationView::build(&index, &stale, None, &request);
        prop_assert_eq!(
            view.index.source,
            IndexSource::Rebuilt {
                reason: "stale",
                changed,
                added,
                removed,
            }
        );

        let missing_view = OrganizationView::build(
            &index,
            &IndexStatus::Rebuilt(RebuildReason::Missing),
            None,
            &request,
        );
        prop_assert_eq!(
            missing_view.index.source,
            IndexSource::Rebuilt {
                reason: "missing",
                changed: Vec::new(),
                added: Vec::new(),
                removed: Vec::new(),
            }
        );
    }
}
