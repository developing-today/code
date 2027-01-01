//! Property-based tests for `id_worlds::creator_endpoint` authorization,
//! `OptOutList` sorting/idempotence, `serve` total recomputation, and JSON
//! schema-version round-trips.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardTotals, QueueCounts, WorldDashboard,
};
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, EndpointView,
    OPT_OUT_SCHEMA_VERSION, OptOutList, serve, serve_world, served_world_ids,
};
use proptest::prelude::*;

fn hex64_lower() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn world_id_str() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

fn arb_world_row(
    id: String,
    joins: u64,
    revokes: u64,
    runs: u64,
    drafts: u64,
    pubs: u64,
) -> WorldDashboard {
    WorldDashboard {
        world_id: id,
        journal_bytes: 128,
        journal_entries: 4,
        journal_version: 1,
        torn_tail: false,
        joins_issued: joins,
        joins_revoked: revokes,
        program_runs: runs,
        active_module: None,
        draft_programs: drafts,
        published_programs: pubs,
        queue_open: 0,
        queue_closed: 0,
        last_activity_ms: Some(1_000),
    }
}

proptest! {
    #[test]
    fn opt_out_list_is_sorted_deduplicated_and_json_roundtrips(
        author in hex64_lower(),
        bad_author in "[0-9a-f]{0,63}",
        to_add in prop::collection::vec(world_id_str(), 0..10),
        to_remove in prop::collection::vec(world_id_str(), 0..6),
    ) {
        prop_assert!(matches!(
            OptOutList::new(&bad_author),
            Err(EndpointError::Unauthenticated)
        ));

        let Ok(mut list) = OptOutList::new(&author) else {
            return Err(TestCaseError::fail("OptOutList::new failed on valid hex64 author"));
        };
        prop_assert_eq!(list.schema_version, OPT_OUT_SCHEMA_VERSION);

        let mut expected = BTreeSet::new();
        for w in &to_add {
            list.opt_out(w);
            list.opt_out(w);
            expected.insert(w.clone());
        }
        for w in &to_remove {
            list.opt_in(w);
            expected.remove(w);
        }

        let expected_vec: Vec<String> = expected.iter().cloned().collect();
        prop_assert_eq!(&list.worlds, &expected_vec);
        for w in &to_add {
            prop_assert_eq!(list.is_opted_out(w), expected.contains(w));
        }

        let Ok(json) = list.to_json() else {
            return Err(TestCaseError::fail("OptOutList::to_json failed"));
        };
        prop_assert_eq!(OptOutList::from_json(&json), Some(list.clone()));

        let mut bad_ver = list;
        bad_ver.schema_version = OPT_OUT_SCHEMA_VERSION.saturating_add(1);
        let Ok(bad_json) = bad_ver.to_json() else {
            return Err(TestCaseError::fail("bad version to_json failed"));
        };
        prop_assert_eq!(OptOutList::from_json(&bad_json), None);
    }

    #[test]
    fn serve_filters_opted_out_worlds_recomputes_totals_and_roundtrips(
        author in hex64_lower(),
        specs in prop::collection::vec(
            (world_id_str(), 0u64..1000, 0u64..1000, 0u64..1000, 0u64..100, 0u64..100, any::<bool>()),
            0..8,
        ),
        built_at_ms in any::<u64>(),
    ) {
        let Ok(mut opt_out) = OptOutList::new(&author) else {
            return Err(TestCaseError::fail("OptOutList::new failed"));
        };

        let mut seen = BTreeSet::new();
        let mut worlds = Vec::new();
        for (id, j, r, runs, d, p, hide) in specs {
            if seen.insert(id.clone()) {
                if hide {
                    opt_out.opt_out(&id);
                }
                worlds.push(arb_world_row(id, j, r, runs, d, p));
            }
        }
        worlds.sort_by(|a, b| a.world_id.cmp(&b.world_id));

        let dashboard = AuthorDashboard {
            schema_version: DASHBOARD_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms,
            worlds: worlds.clone(),
            queue: QueueCounts::default(),
            totals: DashboardTotals::default(),
        };
        let caller = CallerAuth {
            author,
            role: EndpointRole::Author,
        };

        let Ok(view) = serve(&dashboard, Some(&caller), &opt_out) else {
            return Err(TestCaseError::fail("serve failed for authenticated author"));
        };

        prop_assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
        prop_assert_eq!(view.built_at_ms, built_at_ms);

        let expected_worlds: Vec<WorldDashboard> = worlds
            .iter()
            .filter(|w| !opt_out.is_opted_out(&w.world_id))
            .cloned()
            .collect();
        prop_assert_eq!(&view.worlds, &expected_worlds);

        let expected_ids: Vec<String> = expected_worlds.iter().map(|w| w.world_id.clone()).collect();
        prop_assert_eq!(served_world_ids(&dashboard, &opt_out), expected_ids);

        let mut sum_joins: u64 = 0;
        let mut sum_revoked: u64 = 0;
        let mut sum_runs: u64 = 0;
        let mut sum_drafts: u64 = 0;
        let mut sum_pubs: u64 = 0;
        for w in &expected_worlds {
            sum_joins = sum_joins.saturating_add(w.joins_issued);
            sum_revoked = sum_revoked.saturating_add(w.joins_revoked);
            sum_runs = sum_runs.saturating_add(w.program_runs);
            sum_drafts = sum_drafts.saturating_add(w.draft_programs);
            sum_pubs = sum_pubs.saturating_add(w.published_programs);
            prop_assert_eq!(view.world(&w.world_id), Some(w));
            let Ok(single) = serve_world(&dashboard, Some(&caller), &opt_out, &w.world_id) else {
                return Err(TestCaseError::fail("serve_world failed for served world"));
            };
            prop_assert_eq!(&single, w);
        }
        prop_assert_eq!(view.totals.worlds, u64::try_from(expected_worlds.len()).unwrap_or(u64::MAX));
        prop_assert_eq!(view.totals.joins_issued, sum_joins);
        prop_assert_eq!(view.totals.joins_revoked, sum_revoked);
        prop_assert_eq!(view.totals.program_runs, sum_runs);
        prop_assert_eq!(view.totals.draft_programs, sum_drafts);
        prop_assert_eq!(view.totals.published_programs, sum_pubs);

        // JSON round-trip and schema version gate
        let Ok(json) = view.to_json() else {
            return Err(TestCaseError::fail("EndpointView::to_json failed"));
        };
        prop_assert_eq!(EndpointView::from_json(&json), Some(view.clone()));
        let mut wrong_ver = view;
        wrong_ver.schema_version = ENDPOINT_SCHEMA_VERSION.saturating_add(1);
        let Ok(wrong_json) = wrong_ver.to_json() else {
            return Err(TestCaseError::fail("wrong version EndpointView::to_json failed"));
        };
        prop_assert_eq!(EndpointView::from_json(&wrong_json), None);
    }

    #[test]
    fn authorization_and_world_not_served_refusals_are_enforced(
        author in hex64_lower(),
        other_author in hex64_lower(),
        world_id in world_id_str(),
        unknown_id in world_id_str(),
    ) {
        prop_assume!(author != other_author);
        prop_assume!(world_id != unknown_id);

        let dashboard = AuthorDashboard {
            schema_version: DASHBOARD_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms: 42,
            worlds: vec![arb_world_row(world_id.clone(), 1, 0, 2, 0, 1)],
            queue: QueueCounts::default(),
            totals: DashboardTotals::default(),
        };
        let Ok(mut opt_out) = OptOutList::new(&author) else {
            return Err(TestCaseError::fail("OptOutList::new failed"));
        };
        opt_out.opt_out(&world_id);

        // Missing or malformed caller
        prop_assert!(matches!(serve(&dashboard, None, &opt_out), Err(EndpointError::Unauthenticated)));
        let bad_caller = CallerAuth {
            author: "not-hex".to_owned(),
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&bad_caller), &opt_out),
            Err(EndpointError::Unauthenticated)
        ));

        // Non-author roles refused even with matching author key
        for role in [EndpointRole::Moderator, EndpointRole::Visitor] {
            let role_caller = CallerAuth {
                author: author.clone(),
                role,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&role_caller), &opt_out),
                Err(EndpointError::WrongRole { role: r }) if r == role
            ), "expected WrongRole for non-author caller");
        }

        // Different authenticated author refused
        let other_caller = CallerAuth {
            author: other_author,
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&other_caller), &opt_out),
            Err(EndpointError::NotAuthor)
        ));

        // Opted-out world and absent world both yield WorldNotServed
        let valid_caller = CallerAuth {
            author,
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve_world(&dashboard, Some(&valid_caller), &opt_out, &world_id),
            Err(EndpointError::WorldNotServed)
        ));
        prop_assert!(matches!(
            serve_world(&dashboard, Some(&valid_caller), &opt_out, &unknown_id),
            Err(EndpointError::WorldNotServed)
        ));
    }
}
