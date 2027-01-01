//! Additive property-based and boundary tests for `id_worlds::creator_endpoint`
//! (`serve`, `serve_world`, `served_world_ids`, `OptOutList`, `EndpointView`,
//! `CallerAuth`, `EndpointRole`, and `EndpointError`; Refs #20785).

use std::collections::BTreeSet;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardTotals, QueueCounts, WorldDashboard,
};
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, EndpointView,
    OPT_OUT_SCHEMA_VERSION, OptOutList, serve, serve_world, served_world_ids,
};
use id_worlds::world::MAX_JOURNAL_VERSION;
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn hex_key_strategy() -> impl Strategy<Value = String> {
    prop::array::uniform32(any::<u8>()).prop_map(|bytes| encode_hex(&bytes))
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,11}"
}

fn counter_strategy() -> impl Strategy<Value = u64> {
    prop_oneof![
        0_u64..=1000_u64,
        Just(u64::MAX.saturating_sub(5)),
        Just(u64::MAX),
    ]
}

fn make_world_row(
    world_id: String,
    joins_issued: u64,
    joins_revoked: u64,
    program_runs: u64,
    draft_programs: u64,
    published_programs: u64,
) -> WorldDashboard {
    WorldDashboard {
        world_id,
        journal_bytes: 128,
        journal_entries: 2,
        journal_version: MAX_JOURNAL_VERSION,
        torn_tail: false,
        joins_issued,
        joins_revoked,
        program_runs,
        active_module: None,
        draft_programs,
        published_programs,
        queue_open: 0,
        queue_closed: 0,
        last_activity_ms: Some(1_000),
    }
}

fn make_dashboard(
    author: String,
    built_at_ms: u64,
    mut worlds: Vec<WorldDashboard>,
) -> AuthorDashboard {
    let mut seen = BTreeSet::new();
    worlds.retain(|w| seen.insert(w.world_id.clone()));
    worlds.sort_by(|a, b| a.world_id.cmp(&b.world_id));
    AuthorDashboard {
        schema_version: DASHBOARD_SCHEMA_VERSION,
        author,
        built_at_ms,
        worlds,
        queue: QueueCounts::default(),
        totals: DashboardTotals::default(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_serve_recomputes_saturating_totals_and_never_leaks_opted_out_worlds(
        author in hex_key_strategy(),
        built_at_ms in any::<u64>(),
        rows in proptest::collection::vec(
            (
                world_id_strategy(),
                counter_strategy(),
                counter_strategy(),
                counter_strategy(),
                counter_strategy(),
                counter_strategy(),
                any::<bool>(),
            ),
            0..=10,
        ),
    ) {
        let Ok(mut opted_out) = OptOutList::new(&author) else {
            return Err(TestCaseError::fail("valid 64-char hex author must construct OptOutList"));
        };
        let mut raw_worlds = Vec::new();
        for (id, ji, jr, pr, dp, pp, hide) in rows {
            if hide {
                opted_out.opt_out(&id);
            }
            raw_worlds.push(make_world_row(id, ji, jr, pr, dp, pp));
        }

        let dashboard = make_dashboard(author.clone(), built_at_ms, raw_worlds);
        let caller = CallerAuth {
            author: author.clone(),
            role: EndpointRole::Author,
        };

        let Ok(view) = serve(&dashboard, Some(&caller), &opted_out) else {
            return Err(TestCaseError::fail("authorized author serve must succeed"));
        };

        prop_assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
        prop_assert_eq!(&view.author, &author);
        prop_assert_eq!(view.built_at_ms, built_at_ms);
        prop_assert_eq!(&view.queue, &dashboard.queue);

        let expected_worlds: Vec<WorldDashboard> = dashboard
            .worlds
            .iter()
            .filter(|w| !opted_out.is_opted_out(&w.world_id))
            .cloned()
            .collect();
        prop_assert_eq!(&view.worlds, &expected_worlds);

        let expected_ids: Vec<String> =
            expected_worlds.iter().map(|w| w.world_id.clone()).collect();
        prop_assert_eq!(served_world_ids(&dashboard, &opted_out), expected_ids);

        let mut exp_ji = 0_u64;
        let mut exp_jr = 0_u64;
        let mut exp_pr = 0_u64;
        let mut exp_dp = 0_u64;
        let mut exp_pp = 0_u64;
        for w in &expected_worlds {
            exp_ji = exp_ji.saturating_add(w.joins_issued);
            exp_jr = exp_jr.saturating_add(w.joins_revoked);
            exp_pr = exp_pr.saturating_add(w.program_runs);
            exp_dp = exp_dp.saturating_add(w.draft_programs);
            exp_pp = exp_pp.saturating_add(w.published_programs);
        }

        let expected_world_count = u64::try_from(expected_worlds.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(view.totals.worlds, expected_world_count);
        prop_assert_eq!(view.totals.joins_issued, exp_ji);
        prop_assert_eq!(view.totals.joins_revoked, exp_jr);
        prop_assert_eq!(view.totals.program_runs, exp_pr);
        prop_assert_eq!(view.totals.draft_programs, exp_dp);
        prop_assert_eq!(view.totals.published_programs, exp_pp);

        for w in &dashboard.worlds {
            let single = serve_world(&dashboard, Some(&caller), &opted_out, &w.world_id);
            if opted_out.is_opted_out(&w.world_id) {
                prop_assert!(matches!(single, Err(EndpointError::WorldNotServed)));
                prop_assert!(view.world(&w.world_id).is_none());
            } else {
                prop_assert!(matches!(single, Ok(ref row) if row == w));
                prop_assert_eq!(view.world(&w.world_id), Some(w));
            }
        }
    }

    #[test]
    fn prop_authorization_precedence_unauthenticated_before_role_before_author(
        owner in hex_key_strategy(),
        other in hex_key_strategy(),
        bad_key in "[^0-9a-f]{1,16}|[0-9a-f]{0,63}|[0-9a-f]{65,72}",
        role_idx in 0_u8..3_u8,
    ) {
        let dashboard = make_dashboard(
            owner.clone(),
            10,
            vec![make_world_row("w-one".to_owned(), 1, 0, 1, 0, 1)],
        );
        let Ok(opted_out) = OptOutList::new(&owner) else {
            return Err(TestCaseError::fail("valid owner key must construct OptOutList"));
        };
        let role = match role_idx {
            0 => EndpointRole::Author,
            1 => EndpointRole::Moderator,
            _ => EndpointRole::Visitor,
        };

        // 1. Missing caller -> Unauthenticated.
        prop_assert!(matches!(
            serve(&dashboard, None, &opted_out),
            Err(EndpointError::Unauthenticated)
        ));
        prop_assert!(matches!(
            serve_world(&dashboard, None, &opted_out, "w-one"),
            Err(EndpointError::Unauthenticated)
        ));

        // 2. Malformed author key -> Unauthenticated even when role != Author.
        let malformed = CallerAuth {
            author: bad_key,
            role,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&malformed), &opted_out),
            Err(EndpointError::Unauthenticated)
        ));
        prop_assert!(matches!(
            serve_world(&dashboard, Some(&malformed), &opted_out, "w-one"),
            Err(EndpointError::Unauthenticated)
        ));

        // 3. Valid key + role check precedes author equality check.
        let caller = CallerAuth {
            author: other.clone(),
            role,
        };
        let res = serve(&dashboard, Some(&caller), &opted_out);
        let world_res = serve_world(&dashboard, Some(&caller), &opted_out, "w-one");
        if role != EndpointRole::Author {
            // Explicit messages: prop_assert! stringifies a bare condition into
            // a format string, where the struct-variant braces do not parse.
            prop_assert!(
                matches!(res, Err(EndpointError::WrongRole { role: r }) if r == role),
                "expected WrongRole carrying the presented role"
            );
            prop_assert!(
                matches!(world_res, Err(EndpointError::WrongRole { role: r }) if r == role),
                "expected WrongRole carrying the presented role"
            );
        } else if other != owner {
            prop_assert!(matches!(res, Err(EndpointError::NotAuthor)));
            prop_assert!(matches!(world_res, Err(EndpointError::NotAuthor)));
        } else {
            prop_assert!(res.is_ok());
            prop_assert!(world_res.is_ok());
        }
    }

    #[test]
    fn prop_serde_deny_unknown_fields_and_schema_version_guards(
        author in hex_key_strategy(),
        bad_version in prop_oneof![Just(0_u32), 2_u32..=1000_u32],
    ) {
        let Ok(mut list) = OptOutList::new(&author) else {
            return Err(TestCaseError::fail("valid author must construct OptOutList"));
        };
        list.opt_out("w-hidden");
        let Ok(list_json) = list.to_json() else {
            return Err(TestCaseError::fail("OptOutList::to_json must succeed"));
        };
        prop_assert_eq!(OptOutList::from_json(&list_json), Some(list.clone()));

        // Unknown field rejected on OptOutList.
        let Ok(mut list_val) = serde_json::from_str::<serde_json::Value>(&list_json) else {
            return Err(TestCaseError::fail("list JSON must parse"));
        };
        if let Some(obj) = list_val.as_object_mut() {
            obj.insert("extra_field".to_owned(), serde_json::json!(1));
        }
        let Ok(tampered_list) = serde_json::to_string(&list_val) else {
            return Err(TestCaseError::fail("tampered list must serialize"));
        };
        prop_assert!(OptOutList::from_json(&tampered_list).is_none());

        // Wrong schema_version rejected on OptOutList.
        let Ok(mut ver_list) = serde_json::from_str::<serde_json::Value>(&list_json) else {
            return Err(TestCaseError::fail("list JSON must parse"));
        };
        if let Some(obj) = ver_list.as_object_mut() {
            obj.insert("schema_version".to_owned(), serde_json::json!(bad_version));
        }
        let Ok(bad_ver_list) = serde_json::to_string(&ver_list) else {
            return Err(TestCaseError::fail("bad version list must serialize"));
        };
        prop_assert!(OptOutList::from_json(&bad_ver_list).is_none());

        // EndpointView round-trip, unknown-field rejection, and schema guard.
        let dashboard = make_dashboard(author.clone(), 77, Vec::new());
        let caller = CallerAuth {
            author,
            role: EndpointRole::Author,
        };
        let Ok(view) = serve(&dashboard, Some(&caller), &list) else {
            return Err(TestCaseError::fail("serve must succeed"));
        };
        let Ok(view_json) = view.to_json() else {
            return Err(TestCaseError::fail("EndpointView::to_json must succeed"));
        };
        prop_assert_eq!(EndpointView::from_json(&view_json), Some(view));

        let Ok(mut view_val) = serde_json::from_str::<serde_json::Value>(&view_json) else {
            return Err(TestCaseError::fail("view JSON must parse"));
        };
        if let Some(obj) = view_val.as_object_mut() {
            obj.insert("extra_field".to_owned(), serde_json::json!("bad"));
        }
        let Ok(tampered_view) = serde_json::to_string(&view_val) else {
            return Err(TestCaseError::fail("tampered view must serialize"));
        };
        prop_assert!(EndpointView::from_json(&tampered_view).is_none());

        // CallerAuth denies unknown fields.
        let Ok(caller_json) = serde_json::to_string(&caller) else {
            return Err(TestCaseError::fail("CallerAuth must serialize"));
        };
        let Ok(mut caller_val) = serde_json::from_str::<serde_json::Value>(&caller_json) else {
            return Err(TestCaseError::fail("caller JSON must parse"));
        };
        if let Some(obj) = caller_val.as_object_mut() {
            obj.insert("extra".to_owned(), serde_json::json!(true));
        }
        let Ok(tampered_caller) = serde_json::to_string(&caller_val) else {
            return Err(TestCaseError::fail("tampered caller must serialize"));
        };
        prop_assert!(serde_json::from_str::<CallerAuth>(&tampered_caller).is_err());
    }

    #[test]
    fn prop_opt_out_opt_in_set_algebra_and_idempotence(
        author in hex_key_strategy(),
        ops in proptest::collection::vec((world_id_strategy(), any::<bool>()), 0..=40),
    ) {
        let Ok(mut list) = OptOutList::new(&author) else {
            return Err(TestCaseError::fail("valid author must construct OptOutList"));
        };
        let mut expected = BTreeSet::new();

        for (id, do_opt_out) in ops {
            if do_opt_out {
                list.opt_out(&id);
                list.opt_out(&id);
                expected.insert(id);
            } else {
                list.opt_in(&id);
                list.opt_in(&id);
                expected.remove(&id);
            }
            let expected_vec: Vec<String> = expected.iter().cloned().collect();
            prop_assert_eq!(&list.worlds, &expected_vec);
            prop_assert_eq!(list.schema_version, OPT_OUT_SCHEMA_VERSION);
        }
    }
}

#[test]
fn boundary_all_worlds_opted_out_yields_zero_totals_and_empty_served_ids() {
    let author = "cd".repeat(32);
    let dashboard = make_dashboard(
        author.clone(),
        1234,
        vec![
            make_world_row("w-a".to_owned(), 10, 2, 5, 1, 3),
            make_world_row("w-b".to_owned(), 20, 4, 8, 2, 6),
        ],
    );
    let Ok(mut opted_out) = OptOutList::new(&author) else {
        unreachable!("valid author key must construct OptOutList");
    };
    opted_out.opt_out("w-a");
    opted_out.opt_out("w-b");

    let caller = CallerAuth {
        author,
        role: EndpointRole::Author,
    };
    let Ok(view) = serve(&dashboard, Some(&caller), &opted_out) else {
        unreachable!("authorized author serve must succeed");
    };
    assert!(view.worlds.is_empty());
    assert_eq!(view.totals, DashboardTotals::default());
    assert!(served_world_ids(&dashboard, &opted_out).is_empty());
    assert!(matches!(
        serve_world(&dashboard, Some(&caller), &opted_out, "w-a"),
        Err(EndpointError::WorldNotServed)
    ));
    assert!(matches!(
        serve_world(&dashboard, Some(&caller), &opted_out, "w-b"),
        Err(EndpointError::WorldNotServed)
    ));
}

#[test]
fn boundary_uppercase_hex_author_rejected_and_role_snake_case_serde() {
    let upper = "AB".repeat(32);
    assert!(matches!(
        OptOutList::new(&upper),
        Err(EndpointError::Unauthenticated)
    ));

    let lower = "ab".repeat(32);
    let dashboard = make_dashboard(lower.clone(), 1, Vec::new());
    let Ok(opted_out) = OptOutList::new(&lower) else {
        unreachable!("valid author key must construct OptOutList");
    };
    let upper_caller = CallerAuth {
        author: upper,
        role: EndpointRole::Author,
    };
    assert!(matches!(
        serve(&dashboard, Some(&upper_caller), &opted_out),
        Err(EndpointError::Unauthenticated)
    ));

    assert_eq!(
        serde_json::to_string(&EndpointRole::Author).ok().as_deref(),
        Some("\"author\"")
    );
    assert_eq!(
        serde_json::to_string(&EndpointRole::Moderator)
            .ok()
            .as_deref(),
        Some("\"moderator\"")
    );
    assert_eq!(
        serde_json::to_string(&EndpointRole::Visitor)
            .ok()
            .as_deref(),
        Some("\"visitor\"")
    );
    assert!(serde_json::from_str::<EndpointRole>("\"Author\"").is_err());
}
