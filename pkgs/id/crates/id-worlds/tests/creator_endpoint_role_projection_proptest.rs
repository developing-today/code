//! Property-based tests for `id_worlds::creator_endpoint` authorization,
//! role gating, opt-out projection totals, and JSON schema version guards.

use std::collections::BTreeSet;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardTotals, QueueCounts, WorldDashboard,
};
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, EndpointView,
    OPT_OUT_SCHEMA_VERSION, OptOutList, serve, serve_world, served_world_ids,
};
use proptest::prelude::*;

fn hex_key_from_bytes(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn arb_hex_key() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(hex_key_from_bytes)
}

fn arb_world_row(world_id: String) -> impl Strategy<Value = WorldDashboard> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<bool>(),
        prop_oneof![0_u64..1000_u64, Just(u64::MAX - 5), Just(u64::MAX)],
        prop_oneof![0_u64..1000_u64, Just(u64::MAX - 3), Just(u64::MAX)],
        prop_oneof![0_u64..1000_u64, Just(u64::MAX - 1)],
        0_u64..500_u64,
        0_u64..500_u64,
        0_u64..200_u64,
        0_u64..200_u64,
        prop::option::of(any::<u64>()),
    )
        .prop_map(
            move |(
                journal_bytes,
                journal_entries,
                torn_tail,
                joins_issued,
                joins_revoked,
                program_runs,
                draft_programs,
                published_programs,
                queue_open,
                queue_closed,
                last_activity_ms,
            )| WorldDashboard {
                world_id: world_id.clone(),
                journal_bytes,
                journal_entries,
                journal_version: 1,
                torn_tail,
                joins_issued,
                joins_revoked,
                program_runs,
                active_module: None,
                draft_programs,
                published_programs,
                queue_open,
                queue_closed,
                last_activity_ms,
            },
        )
}

fn arb_world_rows() -> impl Strategy<Value = Vec<(WorldDashboard, bool)>> {
    prop::collection::btree_set("[a-z][a-z0-9_-]{1,10}", 0..8).prop_flat_map(|ids| {
        let strategies: Vec<_> = ids
            .into_iter()
            .map(|id| (arb_world_row(id), any::<bool>()))
            .collect();
        strategies
    })
}

fn build_dashboard(
    author: String,
    built_at_ms: u64,
    worlds: Vec<WorldDashboard>,
) -> AuthorDashboard {
    let mut totals = DashboardTotals {
        worlds: u64::try_from(worlds.len()).unwrap_or(u64::MAX),
        ..DashboardTotals::default()
    };
    for w in &worlds {
        totals.joins_issued = totals.joins_issued.saturating_add(w.joins_issued);
        totals.joins_revoked = totals.joins_revoked.saturating_add(w.joins_revoked);
        totals.program_runs = totals.program_runs.saturating_add(w.program_runs);
        totals.draft_programs = totals.draft_programs.saturating_add(w.draft_programs);
        totals.published_programs = totals
            .published_programs
            .saturating_add(w.published_programs);
    }
    AuthorDashboard {
        schema_version: DASHBOARD_SCHEMA_VERSION,
        author,
        built_at_ms,
        worlds,
        queue: QueueCounts {
            open_reports: 3,
            closed_reports: 5,
            open_appeals: 1,
            closed_appeals: 2,
        },
        totals,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn auth_and_role_gating_fail_closed_precedence(
        author_a in arb_hex_key(),
        author_b in arb_hex_key(),
        bad_key in "[g-z]{1,20}",
        non_author_role in prop_oneof![Just(EndpointRole::Moderator), Just(EndpointRole::Visitor)],
        built_at_ms in any::<u64>(),
    ) {
        prop_assume!(author_a != author_b);
        let dashboard = build_dashboard(author_a.clone(), built_at_ms, Vec::new());
        let opt_out = OptOutList::new(&author_a);
        prop_assert!(opt_out.is_ok());
        if let Ok(opt_out) = opt_out {
            // Missing caller -> Unauthenticated.
            prop_assert!(matches!(
                serve(&dashboard, None, &opt_out),
                Err(EndpointError::Unauthenticated)
            ));

            // Malformed author key -> Unauthenticated (even with Author role).
            let malformed = CallerAuth {
                author: bad_key,
                role: EndpointRole::Author,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&malformed), &opt_out),
                Err(EndpointError::Unauthenticated)
            ));

            // Non-author role carrying owner's key -> WrongRole.
            let wrong_role = CallerAuth {
                author: author_a.clone(),
                role: non_author_role,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&wrong_role), &opt_out),
                Err(EndpointError::WrongRole { role }) if role == non_author_role
            ), "expected Some");

            // Different valid author carrying Author role -> NotAuthor.
            let other_author = CallerAuth {
                author: author_b,
                role: EndpointRole::Author,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&other_author), &opt_out),
                Err(EndpointError::NotAuthor)
            ));

            // Matching author + Author role -> Ok.
            let valid_caller = CallerAuth {
                author: author_a,
                role: EndpointRole::Author,
            };
            prop_assert!(serve(&dashboard, Some(&valid_caller), &opt_out).is_ok());
        }
    }

    #[test]
    fn opt_out_projection_recomputes_saturating_totals_and_hides_worlds(
        author in arb_hex_key(),
        built_at_ms in any::<u64>(),
        rows_with_flags in arb_world_rows(),
    ) {
        let worlds: Vec<WorldDashboard> = rows_with_flags.iter().map(|(w, _)| w.clone()).collect();
        let dashboard = build_dashboard(author.clone(), built_at_ms, worlds);
        let opt_out_res = OptOutList::new(&author);
        prop_assert!(opt_out_res.is_ok());
        if let Ok(mut opt_out) = opt_out_res {
            for (w, hidden) in &rows_with_flags {
                if *hidden {
                    opt_out.opt_out(&w.world_id);
                }
            }

            let caller = CallerAuth {
                author: author.clone(),
                role: EndpointRole::Author,
            };
            let view_res = serve(&dashboard, Some(&caller), &opt_out);
            prop_assert!(view_res.is_ok());
            if let Ok(view) = view_res {
                let expected_worlds: Vec<WorldDashboard> = rows_with_flags
                    .iter()
                    .filter(|(_, hidden)| !*hidden)
                    .map(|(w, _)| w.clone())
                    .collect();

                prop_assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
                prop_assert_eq!(&view.author, &author);
                prop_assert_eq!(view.built_at_ms, built_at_ms);
                prop_assert_eq!(&view.worlds, &expected_worlds);
                prop_assert_eq!(&view.queue, &dashboard.queue);

                let mut exp_joins_issued = 0_u64;
                let mut exp_joins_revoked = 0_u64;
                let mut exp_program_runs = 0_u64;
                let mut exp_drafts = 0_u64;
                let mut exp_published = 0_u64;
                for w in &expected_worlds {
                    exp_joins_issued = exp_joins_issued.saturating_add(w.joins_issued);
                    exp_joins_revoked = exp_joins_revoked.saturating_add(w.joins_revoked);
                    exp_program_runs = exp_program_runs.saturating_add(w.program_runs);
                    exp_drafts = exp_drafts.saturating_add(w.draft_programs);
                    exp_published = exp_published.saturating_add(w.published_programs);
                }
                prop_assert_eq!(
                    view.totals.worlds,
                    u64::try_from(expected_worlds.len()).unwrap_or(u64::MAX)
                );
                prop_assert_eq!(view.totals.joins_issued, exp_joins_issued);
                prop_assert_eq!(view.totals.joins_revoked, exp_joins_revoked);
                prop_assert_eq!(view.totals.program_runs, exp_program_runs);
                prop_assert_eq!(view.totals.draft_programs, exp_drafts);
                prop_assert_eq!(view.totals.published_programs, exp_published);

                let expected_ids: Vec<String> = expected_worlds
                    .iter()
                    .map(|w| w.world_id.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                prop_assert_eq!(served_world_ids(&dashboard, &opt_out), expected_ids);

                for (w, hidden) in &rows_with_flags {
                    let single = serve_world(&dashboard, Some(&caller), &opt_out, &w.world_id);
                    if *hidden {
                        prop_assert!(matches!(single, Err(EndpointError::WorldNotServed)));
                        prop_assert!(view.world(&w.world_id).is_none());
                    } else {
                        prop_assert!(matches!(single, Ok(ref found) if found == w));
                        prop_assert_eq!(view.world(&w.world_id), Some(w));
                    }
                }
                // Absent world yields the identical WorldNotServed error as an opted-out world.
                prop_assert!(matches!(
                    serve_world(&dashboard, Some(&caller), &opt_out, "__nonexistent_world__"),
                    Err(EndpointError::WorldNotServed)
                ));
            }
        }
    }

    #[test]
    fn opt_out_list_idempotence_and_json_schema_guard(
        author in arb_hex_key(),
        ids in prop::collection::vec("[a-z][a-z0-9_-]{1,8}", 0..12),
        wrong_version in (0_u32..100_u32).prop_filter("non-current version", |v| *v != OPT_OUT_SCHEMA_VERSION),
    ) {
        let list_res = OptOutList::new(&author);
        prop_assert!(list_res.is_ok());
        if let Ok(mut list) = list_res {
            for id in &ids {
                list.opt_out(id);
                list.opt_out(id);
            }
            let expected_set: BTreeSet<String> = ids.iter().cloned().collect();
            let expected_vec: Vec<String> = expected_set.iter().cloned().collect();
            prop_assert_eq!(&list.worlds, &expected_vec);

            for id in &expected_set {
                prop_assert!(list.is_opted_out(id));
            }

            let encoded = list.to_json();
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                prop_assert_eq!(OptOutList::from_json(&json), Some(list.clone()));
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) {
                    val["schema_version"] = serde_json::json!(wrong_version);
                    if let Ok(bad_json) = serde_json::to_string(&val) {
                        prop_assert_eq!(OptOutList::from_json(&bad_json), None);
                    }
                }
            }

            if let Some(first) = expected_vec.first() {
                list.opt_in(first);
                prop_assert!(!list.is_opted_out(first));
            }
        }
    }

    #[test]
    fn endpoint_view_json_roundtrip_and_schema_guard(
        author in arb_hex_key(),
        built_at_ms in any::<u64>(),
        rows_with_flags in arb_world_rows(),
        wrong_version in (0_u32..100_u32).prop_filter("non-current version", |v| *v != ENDPOINT_SCHEMA_VERSION),
    ) {
        let worlds: Vec<WorldDashboard> = rows_with_flags.into_iter().map(|(w, _)| w).collect();
        let dashboard = build_dashboard(author.clone(), built_at_ms, worlds);
        let opt_out_res = OptOutList::new(&author);
        prop_assert!(opt_out_res.is_ok());
        if let Ok(opt_out) = opt_out_res {
            let caller = CallerAuth {
                author,
                role: EndpointRole::Author,
            };
            let view_res = serve(&dashboard, Some(&caller), &opt_out);
            prop_assert!(view_res.is_ok());
            if let Ok(view) = view_res {
                let encoded = view.to_json();
                prop_assert!(encoded.is_ok());
                if let Ok(json) = encoded {
                    prop_assert_eq!(EndpointView::from_json(&json), Some(view));
                    if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) {
                        val["schema_version"] = serde_json::json!(wrong_version);
                        if let Ok(bad_json) = serde_json::to_string(&val) {
                            prop_assert_eq!(EndpointView::from_json(&bad_json), None);
                        }
                    }
                }
            }
        }
    }
}
