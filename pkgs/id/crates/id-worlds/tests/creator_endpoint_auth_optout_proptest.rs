//! Property-based tests for `id_worlds::creator_endpoint` authorization
//! precedence, per-world opt-out filtering, saturating total recomputation,
//! and JSON schema-version gating.

use std::collections::BTreeSet;

use id_worlds::creator_dashboard::{AuthorDashboard, DashboardTotals, QueueCounts, WorldDashboard};
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, EndpointView,
    OPT_OUT_SCHEMA_VERSION, OptOutList, serve, serve_world, served_world_ids,
};
use proptest::prelude::*;

fn bytes_to_lower_hex(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn arb_author_hex() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|b| bytes_to_lower_hex(&b))
}

fn arb_non_author_role() -> impl Strategy<Value = EndpointRole> {
    prop_oneof![Just(EndpointRole::Moderator), Just(EndpointRole::Visitor)]
}

fn arb_world_dashboard(world_id: String) -> impl Strategy<Value = WorldDashboard> {
    let big_or_small = prop_oneof![0u64..1000u64, (u64::MAX - 50)..=u64::MAX];
    (
        big_or_small.clone(),
        big_or_small.clone(),
        big_or_small.clone(),
        big_or_small.clone(),
        big_or_small,
        any::<bool>(),
    )
        .prop_map(
            move |(
                joins_issued,
                joins_revoked,
                program_runs,
                draft_programs,
                published_programs,
                torn_tail,
            )| WorldDashboard {
                world_id: world_id.clone(),
                journal_bytes: 512,
                journal_entries: 10,
                journal_version: 1,
                torn_tail,
                joins_issued,
                joins_revoked,
                program_runs,
                active_module: None,
                draft_programs,
                published_programs,
                queue_open: 1,
                queue_closed: 2,
                last_activity_ms: Some(1_700_000_000_000),
            },
        )
}

fn arb_dashboard() -> impl Strategy<Value = AuthorDashboard> {
    (
        arb_author_hex(),
        any::<u64>(),
        prop::collection::btree_set("[a-z0-9-]{2,12}", 0..8),
        (0u64..50u64, 0u64..50u64, 0u64..50u64, 0u64..50u64),
    )
        .prop_flat_map(|(author, built_at_ms, ids, (or, cr, oa, ca))| {
            let world_strats: Vec<_> = ids.into_iter().map(arb_world_dashboard).collect();
            (
                Just(author),
                Just(built_at_ms),
                world_strats,
                Just((or, cr, oa, ca)),
            )
        })
        .prop_map(|(author, built_at_ms, worlds, (or, cr, oa, ca))| {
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
                schema_version: 1,
                author,
                built_at_ms,
                worlds,
                queue: QueueCounts {
                    open_reports: or,
                    closed_reports: cr,
                    open_appeals: oa,
                    closed_appeals: ca,
                },
                totals,
            }
        })
}

proptest! {
    #[test]
    fn opt_out_list_key_validation_sort_idempotency_and_json(
        author in arb_author_hex(),
        bad_key in "[a-z0-9]{0,63}",
        ops in prop::collection::vec((any::<bool>(), "[a-z0-9-]{1,10}"), 0..24),
        wrong_version in (0u32..10u32).prop_filter("wrong version", |&v| v != OPT_OUT_SCHEMA_VERSION),
    ) {
        prop_assert!(matches!(OptOutList::new(&bad_key), Err(EndpointError::Unauthenticated)));

        let created = OptOutList::new(&author);
        prop_assert!(created.is_ok());
        if let Ok(mut list) = created {
            let mut reference = BTreeSet::new();
            for (do_opt_out, world_id) in ops {
                if do_opt_out {
                    list.opt_out(&world_id);
                    // Second opt_out is idempotent.
                    list.opt_out(&world_id);
                    reference.insert(world_id);
                } else {
                    list.opt_in(&world_id);
                    // Second opt_in is idempotent.
                    list.opt_in(&world_id);
                    reference.remove(&world_id);
                }
            }

            let expected_worlds: Vec<String> = reference.iter().cloned().collect();
            prop_assert_eq!(&list.worlds, &expected_worlds);
            for w in &expected_worlds {
                prop_assert!(list.is_opted_out(w));
            }

            let encoded = list.to_json();
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                prop_assert_eq!(OptOutList::from_json(&json), Some(list.clone()));
            }

            let wrong_ver_json = format!(
                "{{\"schema_version\":{wrong_version},\"author\":\"{author}\",\"worlds\":[]}}"
            );
            prop_assert_eq!(OptOutList::from_json(&wrong_ver_json), None);

            let unknown_field_json = format!(
                "{{\"schema_version\":{OPT_OUT_SCHEMA_VERSION},\"author\":\"{author}\",\"worlds\":[],\"extra\":1}}"
            );
            prop_assert_eq!(OptOutList::from_json(&unknown_field_json), None);
        }
    }

    #[test]
    fn authorize_error_precedence_matrix(
        dashboard in arb_dashboard(),
        other_author in arb_author_hex(),
        bad_key in "[g-z]{1,64}",
        non_author_role in arb_non_author_role(),
    ) {
        prop_assume!(other_author != dashboard.author);
        let opt_out = OptOutList::new(&dashboard.author);
        prop_assert!(opt_out.is_ok());
        if let Ok(list) = opt_out {
            // 1. Missing caller -> Unauthenticated.
            prop_assert!(matches!(
                serve(&dashboard, None, &list),
                Err(EndpointError::Unauthenticated)
            ));
            prop_assert!(matches!(
                serve_world(&dashboard, None, &list, "any"),
                Err(EndpointError::Unauthenticated)
            ));

            // 2. Malformed author key beats WrongRole -> Unauthenticated.
            let bad_caller = CallerAuth {
                author: bad_key,
                role: non_author_role,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&bad_caller), &list),
                Err(EndpointError::Unauthenticated)
            ));

            // 3. Valid key + non-Author role beats NotAuthor -> WrongRole.
            let wrong_role_other = CallerAuth {
                author: other_author.clone(),
                role: non_author_role,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&wrong_role_other), &list),
                Err(EndpointError::WrongRole { role }) if role == non_author_role
            ), "assertion failed");

            // 4. Valid different author + Author role -> NotAuthor.
            let other_author_caller = CallerAuth {
                author: other_author,
                role: EndpointRole::Author,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&other_author_caller), &list),
                Err(EndpointError::NotAuthor)
            ));
        }
    }

    #[test]
    fn serve_excludes_opted_out_and_recomputes_saturating_totals(
        dashboard in arb_dashboard(),
        opt_out_mask in prop::collection::vec(any::<bool>(), 8),
        extra_opt_out in "[a-z]{3,8}",
    ) {
        let opt_out = OptOutList::new(&dashboard.author);
        prop_assert!(opt_out.is_ok());
        if let Ok(mut list) = opt_out {
            for (idx, world) in dashboard.worlds.iter().enumerate() {
                if opt_out_mask.get(idx).copied().unwrap_or(false) {
                    list.opt_out(&world.world_id);
                }
            }
            list.opt_out(&extra_opt_out);

            let caller = CallerAuth {
                author: dashboard.author.clone(),
                role: EndpointRole::Author,
            };
            let served = serve(&dashboard, Some(&caller), &list);
            prop_assert!(served.is_ok());
            if let Ok(view) = served {
                prop_assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
                prop_assert_eq!(&view.author, &dashboard.author);
                prop_assert_eq!(view.built_at_ms, dashboard.built_at_ms);
                prop_assert_eq!(&view.queue, &dashboard.queue);

                let expected_worlds: Vec<WorldDashboard> = dashboard
                    .worlds
                    .iter()
                    .filter(|w| !list.is_opted_out(&w.world_id))
                    .cloned()
                    .collect();
                prop_assert_eq!(&view.worlds, &expected_worlds);

                let mut expected_totals = DashboardTotals {
                    worlds: u64::try_from(expected_worlds.len()).unwrap_or(u64::MAX),
                    ..DashboardTotals::default()
                };
                for w in &expected_worlds {
                    expected_totals.joins_issued =
                        expected_totals.joins_issued.saturating_add(w.joins_issued);
                    expected_totals.joins_revoked =
                        expected_totals.joins_revoked.saturating_add(w.joins_revoked);
                    expected_totals.program_runs =
                        expected_totals.program_runs.saturating_add(w.program_runs);
                    expected_totals.draft_programs =
                        expected_totals.draft_programs.saturating_add(w.draft_programs);
                    expected_totals.published_programs = expected_totals
                        .published_programs
                        .saturating_add(w.published_programs);
                }
                prop_assert_eq!(view.totals, expected_totals);
            }
        }
    }

    #[test]
    fn serve_world_indistinguishable_for_opted_out_and_missing(
        dashboard in arb_dashboard(),
        opt_out_mask in prop::collection::vec(any::<bool>(), 8),
        missing_id in "missing-[a-z0-9]{4,10}",
    ) {
        let opt_out = OptOutList::new(&dashboard.author);
        prop_assert!(opt_out.is_ok());
        if let Ok(mut list) = opt_out {
            for (idx, world) in dashboard.worlds.iter().enumerate() {
                if opt_out_mask.get(idx).copied().unwrap_or(false) {
                    list.opt_out(&world.world_id);
                }
            }
            let caller = CallerAuth {
                author: dashboard.author.clone(),
                role: EndpointRole::Author,
            };
            let view = serve(&dashboard, Some(&caller), &list);
            prop_assert!(view.is_ok());

            let missing_err = serve_world(&dashboard, Some(&caller), &list, &missing_id);
            prop_assert!(matches!(missing_err, Err(EndpointError::WorldNotServed)));
            let missing_msg = missing_err.err().map(|e| e.to_string());

            if let Ok(v) = view {
                for world in &dashboard.worlds {
                    let res = serve_world(&dashboard, Some(&caller), &list, &world.world_id);
                    if list.is_opted_out(&world.world_id) {
                        prop_assert!(matches!(res, Err(EndpointError::WorldNotServed)));
                        prop_assert_eq!(res.err().map(|e| e.to_string()), missing_msg.clone());
                        prop_assert!(v.world(&world.world_id).is_none());
                    } else {
                        prop_assert_eq!(res.ok(), Some(world.clone()));
                        prop_assert_eq!(v.world(&world.world_id), Some(world));
                    }
                }
            }
        }
    }

    #[test]
    fn served_world_ids_matches_sorted_unopted_set(
        dashboard in arb_dashboard(),
        opt_out_mask in prop::collection::vec(any::<bool>(), 8),
    ) {
        let opt_out = OptOutList::new(&dashboard.author);
        prop_assert!(opt_out.is_ok());
        if let Ok(mut list) = opt_out {
            for (idx, world) in dashboard.worlds.iter().enumerate() {
                if opt_out_mask.get(idx).copied().unwrap_or(false) {
                    list.opt_out(&world.world_id);
                }
            }
            let ids = served_world_ids(&dashboard, &list);
            let expected: Vec<String> = dashboard
                .worlds
                .iter()
                .map(|w| w.world_id.clone())
                .filter(|id| !list.is_opted_out(id))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            prop_assert_eq!(ids, expected);
        }
    }

    #[test]
    fn endpoint_view_json_roundtrip_and_schema_gate(
        dashboard in arb_dashboard(),
        wrong_version in (0u32..10u32).prop_filter("wrong version", |&v| v != ENDPOINT_SCHEMA_VERSION),
    ) {
        let opt_out = OptOutList::new(&dashboard.author);
        prop_assert!(opt_out.is_ok());
        if let Ok(list) = opt_out {
            let caller = CallerAuth {
                author: dashboard.author.clone(),
                role: EndpointRole::Author,
            };
            let served = serve(&dashboard, Some(&caller), &list);
            prop_assert!(served.is_ok());
            if let Ok(view) = served {
                let encoded = view.to_json();
                prop_assert!(encoded.is_ok());
                if let Ok(json) = encoded {
                    prop_assert_eq!(EndpointView::from_json(&json), Some(view.clone()));

                    let parsed: Result<serde_json::Value, _> = serde_json::from_str(&json);
                    prop_assert!(parsed.is_ok());
                    if let Ok(mut val) = parsed {
                        if let Some(obj) = val.as_object_mut() {
                            obj.insert(
                                "schema_version".to_owned(),
                                serde_json::Value::from(wrong_version),
                            );
                        }
                        let bad_ver_str = serde_json::to_string(&val);
                        if let Ok(s) = bad_ver_str {
                            prop_assert_eq!(EndpointView::from_json(&s), None);
                        }

                        if let Some(obj) = val.as_object_mut() {
                            obj.insert(
                                "schema_version".to_owned(),
                                serde_json::Value::from(ENDPOINT_SCHEMA_VERSION),
                            );
                            obj.insert(
                                "unexpected_field".to_owned(),
                                serde_json::Value::from(true),
                            );
                        }
                        let extra_str = serde_json::to_string(&val);
                        if let Ok(s) = extra_str {
                            prop_assert_eq!(EndpointView::from_json(&s), None);
                        }
                    }
                }
            }
        }
    }
}
