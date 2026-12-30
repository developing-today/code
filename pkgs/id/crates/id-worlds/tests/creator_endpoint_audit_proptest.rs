//! Property-based tests for `id_worlds::creator_endpoint` authorization gating,
//! opt-out indistinguishability, recomputed served-world totals, and schema-gated
//! JSON round-trips (`src/creator_endpoint.rs`, Refs #20785).

use std::collections::BTreeSet;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardTotals, QueueCounts, WorldDashboard,
};
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, EndpointView,
    OPT_OUT_SCHEMA_VERSION, OptOutList, serve, serve_world, served_world_ids,
};
use proptest::prelude::*;

fn arb_hex32() -> impl Strategy<Value = String> {
    prop::array::uniform32(any::<u8>()).prop_map(|bytes| {
        let mut out = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
        }
        out
    })
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,16}".prop_map(String::from)
}

fn arb_world_row(world_id: String) -> impl Strategy<Value = WorldDashboard> {
    (
        0u64..500,
        0u64..500,
        0u64..500,
        0u64..100,
        0u64..100,
    )
        .prop_map(
            move |(joins_issued, joins_revoked, program_runs, draft_programs, published_programs)| {
                WorldDashboard {
                    world_id: world_id.clone(),
                    journal_bytes: 1024,
                    journal_entries: 10,
                    journal_version: 1,
                    torn_tail: false,
                    joins_issued,
                    joins_revoked,
                    program_runs,
                    active_module: None,
                    draft_programs,
                    published_programs,
                    queue_open: 0,
                    queue_closed: 0,
                    last_activity_ms: None,
                }
            },
        )
}

fn make_dashboard(author: String, built_at_ms: u64, worlds: Vec<WorldDashboard>) -> AuthorDashboard {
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
        queue: QueueCounts::default(),
        totals,
    }
}

proptest! {
    #[test]
    fn opt_out_list_dedupes_sorts_and_roundtrips_json(
        author in arb_hex32(),
        worlds in prop::collection::vec(arb_world_id(), 0..10),
        bad_version in 2u32..100,
    ) {
        prop_assert_eq!(OPT_OUT_SCHEMA_VERSION, 1);
        prop_assert!(matches!(OptOutList::new("not-hex"), Err(EndpointError::Unauthenticated)), "expected the asserted error variant");

        let mut list = match OptOutList::new(&author) {
            Ok(l) => l,
            Err(err) => return Err(TestCaseError::fail(format!("OptOutList::new failed: {err}"))),
        };
        for w in &worlds {
            list.opt_out(w);
            list.opt_out(w);
        }

        let expected: Vec<String> = worlds.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect();
        prop_assert_eq!(&list.worlds, &expected);
        for w in &expected {
            prop_assert!(list.is_opted_out(w));
        }

        let json = match list.to_json() {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("to_json failed: {err}"))),
        };
        prop_assert_eq!(OptOutList::from_json(&json), Some(list.clone()));

        // Wrong schema_version is rejected as None.
        let mut wrong_ver = list.clone();
        wrong_ver.schema_version = bad_version;
        let bad_json = match wrong_ver.to_json() {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("to_json failed: {err}"))),
        };
        prop_assert_eq!(OptOutList::from_json(&bad_json), None);

        // Opting back in removes coverage cleanly.
        for w in &expected {
            list.opt_in(w);
            prop_assert!(!list.is_opted_out(w));
        }
        prop_assert!(list.worlds.is_empty());
    }

    #[test]
    fn authorize_enforces_credentials_role_and_author_identity(
        author_a in arb_hex32(),
        author_b in arb_hex32(),
        non_author_role in prop_oneof![Just(EndpointRole::Moderator), Just(EndpointRole::Visitor)],
    ) {
        prop_assume!(author_a != author_b);
        let dash = make_dashboard(author_a.clone(), 1_000, Vec::new());
        let opt_out = match OptOutList::new(&author_a) {
            Ok(l) => l,
            Err(err) => return Err(TestCaseError::fail(format!("OptOutList::new failed: {err}"))),
        };

        // Missing or malformed credentials -> Unauthenticated.
        prop_assert!(matches!(serve(&dash, None, &opt_out), Err(EndpointError::Unauthenticated)), "expected the asserted error variant");
        let bad_caller = CallerAuth {
            author: "short".to_owned(),
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dash, Some(&bad_caller), &opt_out),
            Err(EndpointError::Unauthenticated)
        ), "expected the asserted error variant");

        // Non-author role -> WrongRole even with matching author key.
        let wrong_role = CallerAuth {
            author: author_a.clone(),
            role: non_author_role,
        };
        prop_assert!(matches!(
            serve(&dash, Some(&wrong_role), &opt_out),
            Err(EndpointError::WrongRole { role }) if role == non_author_role
        ), "expected the asserted error variant");

        // Different author with Author role -> NotAuthor.
        let other_author = CallerAuth {
            author: author_b,
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dash, Some(&other_author), &opt_out),
            Err(EndpointError::NotAuthor)
        ), "expected the asserted error variant");

        // Matching author with Author role succeeds.
        let ok_caller = CallerAuth {
            author: author_a,
            role: EndpointRole::Author,
        };
        prop_assert!(serve(&dash, Some(&ok_caller), &opt_out).is_ok());
    }

    #[test]
    fn serve_recomputes_totals_hides_opted_out_and_roundtrips_view(
        author in arb_hex32(),
        w1 in arb_world_row("alpha".to_owned()),
        w2 in arb_world_row("beta".to_owned()),
        w3 in arb_world_row("gamma".to_owned()),
        opt_out_beta in any::<bool>(),
        built_at_ms in 0u64..1_000_000_000,
    ) {
        let dash = make_dashboard(author.clone(), built_at_ms, vec![w1.clone(), w2.clone(), w3.clone()]);
        let caller = CallerAuth {
            author: author.clone(),
            role: EndpointRole::Author,
        };
        let mut opt_out = match OptOutList::new(&author) {
            Ok(l) => l,
            Err(err) => return Err(TestCaseError::fail(format!("OptOutList::new failed: {err}"))),
        };
        if opt_out_beta {
            opt_out.opt_out("beta");
        }

        let view = match serve(&dash, Some(&caller), &opt_out) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("serve failed: {err}"))),
        };

        let expected_ids = served_world_ids(&dash, &opt_out);
        let actual_ids: Vec<String> = view.worlds.iter().map(|w| w.world_id.clone()).collect();
        prop_assert_eq!(&actual_ids, &expected_ids);

        // Totals equal the exact sum across served worlds only.
        let expected_joins: u64 = view
            .worlds
            .iter()
            .map(|w| w.joins_issued)
            .fold(0, u64::saturating_add);
        let expected_runs: u64 = view
            .worlds
            .iter()
            .map(|w| w.program_runs)
            .fold(0, u64::saturating_add);
        prop_assert_eq!(view.totals.worlds, u64::try_from(view.worlds.len()).unwrap_or(u64::MAX));
        prop_assert_eq!(view.totals.joins_issued, expected_joins);
        prop_assert_eq!(view.totals.program_runs, expected_runs);

        // Opted-out world and absent world both return WorldNotServed.
        prop_assert!(matches!(
            serve_world(&dash, Some(&caller), &opt_out, "nonexistent"),
            Err(EndpointError::WorldNotServed)
        ));
        if opt_out_beta {
            prop_assert!(view.world("beta").is_none());
            prop_assert!(matches!(
                serve_world(&dash, Some(&caller), &opt_out, "beta"),
                Err(EndpointError::WorldNotServed)
            ));
        } else {
            prop_assert_eq!(view.world("beta"), Some(&w2));
            prop_assert_eq!(serve_world(&dash, Some(&caller), &opt_out, "beta").ok(), Some(w2));
        }

        // EndpointView JSON round-trip preserves exact view.
        let json = match view.to_json() {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("view to_json failed: {err}"))),
        };
        prop_assert_eq!(EndpointView::from_json(&json), Some(view));
    }
}
