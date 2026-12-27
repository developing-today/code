//! Property-based tests for [`id_worlds::creator_endpoint`] (Refs #20785).

use std::collections::BTreeSet;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DashboardTotals, QueueCounts, WorldDashboard,
};
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, EndpointView,
    OPT_OUT_SCHEMA_VERSION, OptOutList, serve, serve_world, served_world_ids,
};
use proptest::prelude::*;

fn hex32(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn arb_author_hex() -> impl Strategy<Value = String> {
    prop::array::uniform32(any::<u8>()).prop_map(hex32)
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "world-[a-z0-9]{1,8}"
}

fn arb_world_dashboard(world_id: String) -> impl Strategy<Value = WorldDashboard> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u32>(),
        any::<bool>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::option::of(any::<u64>()),
    )
        .prop_map(
            move |(
                journal_bytes,
                journal_entries,
                journal_version,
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
                journal_version,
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

fn arb_queue_counts() -> impl Strategy<Value = QueueCounts> {
    (any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
        |(open_reports, closed_reports, open_appeals, closed_appeals)| QueueCounts {
            open_reports,
            closed_reports,
            open_appeals,
            closed_appeals,
        },
    )
}

fn arb_dashboard() -> impl Strategy<Value = AuthorDashboard> {
    (
        arb_author_hex(),
        any::<u64>(),
        prop::collection::btree_set(arb_world_id(), 0..8),
        arb_queue_counts(),
    )
        .prop_flat_map(|(author, built_at_ms, ids, queue)| {
            let worlds_strat: Vec<_> = ids.into_iter().map(arb_world_dashboard).collect();
            (Just(author), Just(built_at_ms), worlds_strat, Just(queue))
        })
        .prop_map(|(author, built_at_ms, worlds, queue)| {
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
                queue,
                totals,
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn opt_out_list_deduplicates_sorts_and_round_trips_json(
        author in arb_author_hex(),
        adds in prop::collection::vec(arb_world_id(), 0..16),
        removes in prop::collection::vec(arb_world_id(), 0..8),
        bad_version in (0u32..100).prop_filter("non-current schema", |v| *v != OPT_OUT_SCHEMA_VERSION),
    ) {
        let Ok(mut list) = OptOutList::new(&author) else {
            prop_assert!(false, "valid 32-byte lower-case hex author should succeed");
            return Ok(());
        };

        let mut expected: BTreeSet<String> = BTreeSet::new();
        for w in &adds {
            list.opt_out(w);
            list.opt_out(w);
            expected.insert(w.clone());
        }
        for w in &removes {
            list.opt_in(w);
            expected.remove(w);
        }

        let expected_vec: Vec<String> = expected.iter().cloned().collect();
        prop_assert_eq!(&list.worlds, &expected_vec);
        for w in &adds {
            prop_assert_eq!(list.is_opted_out(w), expected.contains(w));
        }

        let Ok(json) = list.to_json() else {
            prop_assert!(false, "OptOutList::to_json should serialize");
            return Ok(());
        };
        prop_assert_eq!(OptOutList::from_json(&json), Some(list));

        let bad_schema = format!(
            r#"{{"schema_version":{bad_version},"author":"{author}","worlds":[]}}"#
        );
        prop_assert_eq!(OptOutList::from_json(&bad_schema), None);

        let unknown_field = format!(
            r#"{{"schema_version":{OPT_OUT_SCHEMA_VERSION},"author":"{author}","worlds":[],"extra":1}}"#
        );
        prop_assert_eq!(OptOutList::from_json(&unknown_field), None);
    }

    #[test]
    fn opt_out_list_new_rejects_malformed_author_keys(
        short_len in 0usize..63,
        non_hex_char in prop_oneof![Just('g'), Just('z'), Just('-'), Just(' ')],
    ) {
        let short = "a".repeat(short_len);
        prop_assert!(matches!(
            OptOutList::new(&short),
            Err(EndpointError::Unauthenticated)
        ));

        let mut bad_hex = "a".repeat(63);
        bad_hex.push(non_hex_char);
        prop_assert!(matches!(
            OptOutList::new(&bad_hex),
            Err(EndpointError::Unauthenticated)
        ));
    }

    #[test]
    fn serve_and_serve_world_enforce_auth_role_and_author_match(
        dashboard in arb_dashboard(),
        other_author in arb_author_hex(),
        non_author_role in prop_oneof![Just(EndpointRole::Moderator), Just(EndpointRole::Visitor)],
        probe_world in arb_world_id(),
    ) {
        let Ok(opted_out) = OptOutList::new(&dashboard.author) else {
            prop_assert!(false, "dashboard author should be valid hex");
            return Ok(());
        };

        prop_assert!(matches!(
            serve(&dashboard, None, &opted_out),
            Err(EndpointError::Unauthenticated)
        ));
        prop_assert!(matches!(
            serve_world(&dashboard, None, &opted_out, &probe_world),
            Err(EndpointError::Unauthenticated)
        ));

        let malformed_caller = CallerAuth {
            author: "not-hex".to_owned(),
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&malformed_caller), &opted_out),
            Err(EndpointError::Unauthenticated)
        ));

        let wrong_role_caller = CallerAuth {
            author: dashboard.author.clone(),
            role: non_author_role,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&wrong_role_caller), &opted_out),
            Err(EndpointError::WrongRole { role }) if role == non_author_role
        ), "assertion failed");
        prop_assert!(matches!(
            serve_world(&dashboard, Some(&wrong_role_caller), &opted_out, &probe_world),
            Err(EndpointError::WrongRole { role }) if role == non_author_role
        ), "assertion failed");

        if other_author != dashboard.author {
            let other_caller = CallerAuth {
                author: other_author,
                role: EndpointRole::Author,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&other_caller), &opted_out),
                Err(EndpointError::NotAuthor)
            ));
            prop_assert!(matches!(
                serve_world(&dashboard, Some(&other_caller), &opted_out, &probe_world),
                Err(EndpointError::NotAuthor)
            ));
        }
    }

    #[test]
    fn serve_excludes_opted_out_worlds_recomputes_saturating_totals_and_round_trips(
        dashboard in arb_dashboard(),
        opt_out_mask in prop::collection::vec(any::<bool>(), 0..8),
        extra_missing in arb_world_id(),
    ) {
        let Ok(mut opted_out) = OptOutList::new(&dashboard.author) else {
            prop_assert!(false, "dashboard author should be valid hex");
            return Ok(());
        };
        for (world, &hide) in dashboard.worlds.iter().zip(opt_out_mask.iter()) {
            if hide {
                opted_out.opt_out(&world.world_id);
            }
        }

        let caller = CallerAuth {
            author: dashboard.author.clone(),
            role: EndpointRole::Author,
        };
        let Ok(view) = serve(&dashboard, Some(&caller), &opted_out) else {
            prop_assert!(false, "authorized author should be served");
            return Ok(());
        };

        prop_assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
        prop_assert_eq!(&view.author, &dashboard.author);
        prop_assert_eq!(view.built_at_ms, dashboard.built_at_ms);
        prop_assert_eq!(&view.queue, &dashboard.queue);

        let mut expected_joins_issued = 0u64;
        let mut expected_joins_revoked = 0u64;
        let mut expected_program_runs = 0u64;
        let mut expected_draft = 0u64;
        let mut expected_published = 0u64;

        for w in &view.worlds {
            prop_assert!(!opted_out.is_opted_out(&w.world_id));
            expected_joins_issued = expected_joins_issued.saturating_add(w.joins_issued);
            expected_joins_revoked = expected_joins_revoked.saturating_add(w.joins_revoked);
            expected_program_runs = expected_program_runs.saturating_add(w.program_runs);
            expected_draft = expected_draft.saturating_add(w.draft_programs);
            expected_published = expected_published.saturating_add(w.published_programs);

            prop_assert_eq!(view.world(&w.world_id), Some(w));
            let single = serve_world(&dashboard, Some(&caller), &opted_out, &w.world_id);
            prop_assert!(matches!(single, Ok(ref row) if row == w));
        }

        prop_assert_eq!(
            view.totals.worlds,
            u64::try_from(view.worlds.len()).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(view.totals.joins_issued, expected_joins_issued);
        prop_assert_eq!(view.totals.joins_revoked, expected_joins_revoked);
        prop_assert_eq!(view.totals.program_runs, expected_program_runs);
        prop_assert_eq!(view.totals.draft_programs, expected_draft);
        prop_assert_eq!(view.totals.published_programs, expected_published);

        let listed = served_world_ids(&dashboard, &opted_out);
        let expected_ids: Vec<String> = view.worlds.iter().map(|w| w.world_id.clone()).collect();
        prop_assert_eq!(listed, expected_ids);

        // Opted-out worlds and missing worlds both return WorldNotServed.
        for hidden in &opted_out.worlds {
            prop_assert_eq!(view.world(hidden), None);
            prop_assert!(matches!(
                serve_world(&dashboard, Some(&caller), &opted_out, hidden),
                Err(EndpointError::WorldNotServed)
            ));
        }
        if !dashboard.worlds.iter().any(|w| w.world_id == extra_missing) {
            prop_assert!(matches!(
                serve_world(&dashboard, Some(&caller), &opted_out, &extra_missing),
                Err(EndpointError::WorldNotServed)
            ));
        }

        let Ok(json) = view.to_json() else {
            prop_assert!(false, "EndpointView::to_json should serialize");
            return Ok(());
        };
        prop_assert_eq!(EndpointView::from_json(&json), Some(view));
    }
}
