//! Property-based audit tests for `id_worlds::creator_org_views`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/creator_org_views.rs`.
//! Run: `gemini-id-worlds-audit-20261227-195047` (Refs #20785).

use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, IndexStatus, ProgramEntry, RebuildReason, WorldEntry,
};
use id_worlds::creator_org_views::{
    Grouping, IndexSource, ORG_VIEW_SCHEMA_VERSION, OrganizationView, Section, UNTAGGED_GROUP,
    ViewRequest, ViewUnavailable, check_schema_version,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use proptest::prelude::*;

const TEST_AUTHOR: &str = "aa11bb22cc33dd44ee55ff66aa11bb22cc33dd44ee55ff66aa11bb22cc33dd44";

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,14}"
}

fn grouping_strategy() -> impl Strategy<Value = Grouping> {
    prop_oneof![
        Just(Grouping::World),
        Just(Grouping::State),
        Just(Grouping::Tag),
    ]
}

fn make_world(world_id: &str) -> WorldEntry {
    WorldEntry {
        world_id: world_id.to_owned(),
        journal_bytes: 128,
        journal_entries: 4,
        journal_version: 12,
        torn_tail: false,
        installs: 1,
        active_module: None,
        last_activity_ms: Some(1_000_000),
    }
}

fn make_program(
    world_id: &str,
    name: &str,
    version: u64,
    state: ProgramPublishState,
    tags: Vec<String>,
) -> ProgramEntry {
    ProgramEntry {
        world_id: world_id.to_owned(),
        program: ProgramIdentity {
            author: TEST_AUTHOR.to_owned(),
            name: name.to_owned(),
            version,
            content_hash: format!("{version:064x}"),
        },
        state,
        description: Some(format!("{name} v{version}")),
        tags,
        installed: false,
        active: false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_check_schema_version_accepts_only_current_major(
        other_version in 0u64..100u64,
    ) {
        let ok_val = serde_json::json!({ "schema_version": ORG_VIEW_SCHEMA_VERSION });
        prop_assert_eq!(check_schema_version(&ok_val), Ok(ORG_VIEW_SCHEMA_VERSION));

        if other_version != u64::from(ORG_VIEW_SCHEMA_VERSION) {
            let bad_val = serde_json::json!({ "schema_version": other_version });
            prop_assert_eq!(check_schema_version(&bad_val), Err(Some(other_version)));
        }

        let missing = serde_json::json!({ "other": 1 });
        prop_assert_eq!(check_schema_version(&missing), Err(None));
    }

    #[test]
    fn prop_organization_view_preserves_totals_json_schema_and_untagged_bucket(
        world_a in ident_strategy(),
        world_b in ident_strategy(),
        prog_a in ident_strategy(),
        prog_b in ident_strategy(),
        grouping in grouping_strategy(),
        now_ms in 10_000u64..1_000_000u64,
    ) {
        prop_assume!(world_a != world_b);
        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: TEST_AUTHOR.to_owned(),
            built_at_ms: now_ms.saturating_sub(1_000),
            worlds: vec![make_world(&world_a), make_world(&world_b)],
            programs: vec![
                make_program(&world_a, &prog_a, 1, ProgramPublishState::Published, vec![]),
                make_program(&world_b, &prog_b, 2, ProgramPublishState::Draft, vec!["arcade".to_owned()]),
            ],
        };

        let mut req = ViewRequest::new(now_ms);
        req.grouping = grouping;
        let view = OrganizationView::build(&index, &IndexStatus::Fresh, None, &req);

        prop_assert_eq!(view.schema_version, ORG_VIEW_SCHEMA_VERSION);
        prop_assert_eq!(view.worlds.len(), 2);
        prop_assert_eq!(view.totals.worlds, 2);
        prop_assert_eq!(view.totals.programs, 2);
        prop_assert_eq!(view.totals.published, 1);
        prop_assert_eq!(view.totals.drafts, 1);
        prop_assert_eq!(
            &view.announcements,
            &Section::Unavailable(ViewUnavailable::ScheduleNotLoaded)
        );
        // By reference: `view` is used below (to_json) and prop_assert_eq!
        // on the field would partially move it (E0382).
        prop_assert_eq!(&view.index.source, &IndexSource::Fresh);

        if grouping == Grouping::Tag {
            prop_assert!(view.groups.iter().any(|g| g.key == UNTAGGED_GROUP));
            prop_assert!(view.groups.iter().any(|g| g.key == "arcade"));
        }

        // JSON serialization passes check_schema_version and renders non-empty text.
        let json_str = match view.to_json() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("to_json failed: {err}"))),
        };
        let parsed: serde_json::Value = match serde_json::from_str(&json_str) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("json parse failed: {err}"))),
        };
        prop_assert_eq!(check_schema_version(&parsed), Ok(ORG_VIEW_SCHEMA_VERSION));
        let text = view.to_text();
        prop_assert!(!text.is_empty());
        prop_assert!(text.contains(ViewUnavailable::ScheduleNotLoaded.describe()));
    }

    #[test]
    fn prop_world_filter_scopes_worlds_and_programs_and_records_rebuild_source(
        world_a in ident_strategy(),
        world_b in ident_strategy(),
        prog_a in ident_strategy(),
        prog_b in ident_strategy(),
        now_ms in 10_000u64..1_000_000u64,
    ) {
        prop_assume!(world_a != world_b);
        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: TEST_AUTHOR.to_owned(),
            built_at_ms: now_ms.saturating_sub(500),
            worlds: vec![make_world(&world_a), make_world(&world_b)],
            programs: vec![
                make_program(&world_a, &prog_a, 1, ProgramPublishState::Published, vec![]),
                make_program(&world_b, &prog_b, 1, ProgramPublishState::Draft, vec![]),
            ],
        };

        let mut req = ViewRequest::new(now_ms);
        req.query.world_id = Some(world_a.clone());
        let status = IndexStatus::Rebuilt(RebuildReason::Missing);
        let view = OrganizationView::build(&index, &status, None, &req);

        prop_assert_eq!(view.worlds.len(), 1);
        prop_assert_eq!(&view.worlds[0].world_id, &world_a);
        for group in &view.groups {
            for row in &group.programs {
                prop_assert_eq!(&row.world_id, &world_a);
            }
        }
        prop_assert!(matches!(
            view.index.source,
            IndexSource::Rebuilt { reason: "missing", .. }
        ), "expected IndexSource::Rebuilt");
    }
}
