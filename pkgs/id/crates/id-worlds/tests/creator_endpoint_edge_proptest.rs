//! Property-based edge-case tests for `id_worlds::creator_endpoint`.
//!
//! Covers `OptOutList` key validation/sorting/JSON schema versioning,
//! `serve` authentication/role/ownership enforcement, opted-out world
//! exclusion with saturating total recomputation, indistinguishable
//! `serve_world` refusal for absent vs opted-out worlds, and `EndpointView`
//! JSON round-trips.

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardTotals, QueueCounts, WorldDashboard,
};
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, EndpointView,
    OPT_OUT_SCHEMA_VERSION, OptOutList, serve, serve_world, served_world_ids,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn hex32_strategy() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|bytes| encode_hex(&bytes))
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,14}"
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
        journal_entries: 4,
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
        last_activity_ms: Some(1_700_000_000_000),
    }
}

fn make_dashboard(author: String, worlds: Vec<WorldDashboard>) -> AuthorDashboard {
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
        built_at_ms: 1_700_000_000_123,
        worlds,
        queue: QueueCounts::default(),
        totals,
    }
}

proptest! {
    #[test]
    fn opt_out_list_sorted_dedup_and_json_version_roundtrip(
        author in hex32_strategy(),
        ids in prop::collection::vec(world_id_strategy(), 0..8),
        bad_ver in 2u32..1000u32,
    ) {
        prop_assert!(matches!(
            OptOutList::new("not-hex"),
            Err(EndpointError::Unauthenticated)
        ));

        let mut list = match OptOutList::new(&author) {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "OptOutList::new failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(list.schema_version, OPT_OUT_SCHEMA_VERSION);

        for id in &ids {
            list.opt_out(id);
            list.opt_out(id);
            prop_assert!(list.is_opted_out(id));
        }

        for pair in list.worlds.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let json = match list.to_json() {
            Ok(j) => j,
            Err(err) => {
                prop_assert!(false, "OptOutList::to_json failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(OptOutList::from_json(&json), Some(list.clone()));

        let bad_json = json.replacen(
            &format!("\"schema_version\":{OPT_OUT_SCHEMA_VERSION}"),
            &format!("\"schema_version\":{bad_ver}"),
            1,
        );
        prop_assert_eq!(OptOutList::from_json(&bad_json), None);

        if let Some(first) = ids.first() {
            list.opt_in(first);
            prop_assert!(!list.is_opted_out(first));
        }
    }

    #[test]
    fn serve_enforces_auth_role_and_author_ownership(
        author in hex32_strategy(),
        other_author in hex32_strategy(),
    ) {
        prop_assume!(author != other_author);
        let dashboard = make_dashboard(author.clone(), Vec::new());
        let opt_out = match OptOutList::new(&author) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "OptOutList::new failed: {err}");
                return Ok(());
            }
        };

        prop_assert!(matches!(
            serve(&dashboard, None, &opt_out),
            Err(EndpointError::Unauthenticated)
        ));

        let bad_hex = CallerAuth {
            author: "short".to_owned(),
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&bad_hex), &opt_out),
            Err(EndpointError::Unauthenticated)
        ));

        for role in [EndpointRole::Moderator, EndpointRole::Visitor] {
            let wrong_role = CallerAuth {
                author: author.clone(),
                role,
            };
            let wrong_role_refused = matches!(
                serve(&dashboard, Some(&wrong_role), &opt_out),
                Err(EndpointError::WrongRole { role: r }) if r == role
            );
            prop_assert!(wrong_role_refused);
        }

        let foreign = CallerAuth {
            author: other_author,
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&foreign), &opt_out),
            Err(EndpointError::NotAuthor)
        ));

        let valid = CallerAuth {
            author,
            role: EndpointRole::Author,
        };
        prop_assert!(serve(&dashboard, Some(&valid), &opt_out).is_ok());
    }

    #[test]
    fn serve_excludes_opted_out_worlds_and_recomputes_saturating_totals(
        author in hex32_strategy(),
        a_joins in any::<u64>(),
        b_joins in any::<u64>(),
        c_joins in any::<u64>(),
        a_runs in 0u64..1000u64,
        c_runs in 0u64..1000u64,
        bad_ver in 2u32..500u32,
    ) {
        let rows = vec![
            make_world_row("w-alpha".to_owned(), a_joins, 1, a_runs, 2, 3),
            make_world_row("w-beta".to_owned(), b_joins, 5, 99, 4, 6),
            make_world_row("w-gamma".to_owned(), c_joins, 2, c_runs, 1, 1),
        ];
        let dashboard = make_dashboard(author.clone(), rows);
        let mut opt_out = match OptOutList::new(&author) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "OptOutList::new failed: {err}");
                return Ok(());
            }
        };
        opt_out.opt_out("w-beta");

        let caller = CallerAuth {
            author,
            role: EndpointRole::Author,
        };
        let view = match serve(&dashboard, Some(&caller), &opt_out) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "serve failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
        prop_assert_eq!(view.totals.worlds, 2);
        prop_assert_eq!(view.totals.joins_issued, a_joins.saturating_add(c_joins));
        prop_assert_eq!(view.totals.program_runs, a_runs.saturating_add(c_runs));
        prop_assert!(view.world("w-beta").is_none());
        prop_assert!(view.world("w-alpha").is_some());
        prop_assert!(view.world("w-gamma").is_some());

        let ids = served_world_ids(&dashboard, &opt_out);
        prop_assert_eq!(ids, vec!["w-alpha".to_owned(), "w-gamma".to_owned()]);

        let json = match view.to_json() {
            Ok(j) => j,
            Err(err) => {
                prop_assert!(false, "EndpointView::to_json failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(EndpointView::from_json(&json), Some(view));

        let bad_json = json.replacen(
            &format!("\"schema_version\":{ENDPOINT_SCHEMA_VERSION}"),
            &format!("\"schema_version\":{bad_ver}"),
            1,
        );
        prop_assert_eq!(EndpointView::from_json(&bad_json), None);
    }

    #[test]
    fn serve_world_treats_missing_and_opted_out_indistinguishably(
        author in hex32_strategy(),
        kept_id in world_id_strategy(),
        hidden_id in world_id_strategy(),
        missing_id in world_id_strategy(),
    ) {
        prop_assume!(kept_id != hidden_id && kept_id != missing_id && hidden_id != missing_id);
        let rows = vec![
            make_world_row(kept_id.clone(), 10, 1, 2, 0, 1),
            make_world_row(hidden_id.clone(), 20, 2, 4, 1, 0),
        ];
        let dashboard = make_dashboard(author.clone(), rows);
        let mut opt_out = match OptOutList::new(&author) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "OptOutList::new failed: {err}");
                return Ok(());
            }
        };
        opt_out.opt_out(&hidden_id);

        let caller = CallerAuth {
            author,
            role: EndpointRole::Author,
        };
        let served = match serve_world(&dashboard, Some(&caller), &opt_out, &kept_id) {
            Ok(row) => row,
            Err(err) => {
                prop_assert!(false, "serve_world failed for kept world: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(served.world_id, kept_id);

        prop_assert!(matches!(
            serve_world(&dashboard, Some(&caller), &opt_out, &hidden_id),
            Err(EndpointError::WorldNotServed)
        ));
        prop_assert!(matches!(
            serve_world(&dashboard, Some(&caller), &opt_out, &missing_id),
            Err(EndpointError::WorldNotServed)
        ));
    }

    #[test]
    fn endpoint_view_world_lookup_matches_served_slice(
        author in hex32_strategy(),
        ids in prop::collection::btree_set(world_id_strategy(), 1..6),
        probe in world_id_strategy(),
    ) {
        let rows: Vec<WorldDashboard> = ids
            .iter()
            .map(|id| make_world_row(id.clone(), 1, 0, 1, 0, 0))
            .collect();
        let dashboard = make_dashboard(author.clone(), rows);
        let opt_out = match OptOutList::new(&author) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "OptOutList::new failed: {err}");
                return Ok(());
            }
        };
        let caller = CallerAuth {
            author,
            role: EndpointRole::Author,
        };
        let view = match serve(&dashboard, Some(&caller), &opt_out) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "serve failed: {err}");
                return Ok(());
            }
        };
        let found = view.world(&probe);
        prop_assert_eq!(found.is_some(), ids.contains(&probe));
        if let Some(row) = found {
            prop_assert_eq!(row.world_id.as_str(), probe.as_str());
        }
    }
}
