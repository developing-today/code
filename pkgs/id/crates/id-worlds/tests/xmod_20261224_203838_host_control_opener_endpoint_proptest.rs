//! Additive property-based tests for `id_worlds::host_control`,
//! `id_worlds::host_opener`, and `id_worlds::creator_endpoint`
//! (Run `20261224-203838`, Rank #5).

use std::collections::BTreeSet;
use std::path::PathBuf;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardTotals, QueueCounts, WorldDashboard,
};
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, EndpointView,
    OPT_OUT_SCHEMA_VERSION, OptOutList, serve, serve_world, served_world_ids,
};
use id_worlds::host_control::{
    CONTROL_SOCKET_NAME, ControlRequest, ControlResponse, parse_source, socket_path,
};
use proptest::prelude::*;

fn to_lower_hex(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn arb_world_row(
    world_id: String,
    joins_issued: u64,
    joins_revoked: u64,
    program_runs: u64,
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
        draft_programs: 1,
        published_programs: 2,
        queue_open: 0,
        queue_closed: 0,
        last_activity_ms: Some(1_000),
    }
}

proptest! {
    #[test]
    fn parse_source_roundtrips_64_hex_and_rejects_invalid_lengths(
        bytes in any::<[u8; 32]>(),
        bad_len in 0usize..63usize,
        dir_seg in "[a-z][a-z0-9_-]{1,16}",
    ) {
        let lower = to_lower_hex(&bytes);
        let Ok(parsed_lower) = parse_source(&lower) else {
            return Err(TestCaseError::fail("valid 64-hex source failed to parse"));
        };
        prop_assert_eq!(parsed_lower, bytes);

        let upper = lower.to_ascii_uppercase();
        let Ok(parsed_upper) = parse_source(&upper) else {
            return Err(TestCaseError::fail("valid uppercase 64-hex source failed to parse"));
        };
        prop_assert_eq!(parsed_upper, bytes);

        let short = &lower[..bad_len];
        prop_assert!(parse_source(short).is_err());

        let mut non_hex = lower.clone();
        non_hex.replace_range(0..1, "z");
        prop_assert!(parse_source(&non_hex).is_err());

        let sock = socket_path(&PathBuf::from(format!("/tmp/{dir_seg}")));
        prop_assert_eq!(
            sock.file_name().and_then(|n| n.to_str()),
            Some(CONTROL_SOCKET_NAME)
        );
    }

    #[test]
    fn control_request_and_response_json_roundtrip(
        world in "[a-z][a-z0-9_-]{1,20}",
        actor in "[a-z][a-z0-9_-]{1,20}",
        ok in any::<bool>(),
        err_msg in proptest::option::of("[a-zA-Z0-9 _:-]{1,32}"),
    ) {
        let requests = [
            ControlRequest::List,
            ControlRequest::Inspect { world: world.clone() },
            ControlRequest::Start { world: world.clone(), actor: actor.clone() },
            ControlRequest::Stop { world: world.clone(), actor: actor.clone() },
            ControlRequest::Archive { world: world.clone(), actor: actor.clone() },
            ControlRequest::Restore { world: world.clone(), actor: actor.clone() },
            ControlRequest::Adopt { world, actor },
        ];

        for req in requests {
            let Ok(json) = serde_json::to_string(&req) else {
                return Err(TestCaseError::fail("ControlRequest serialize failed"));
            };
            let Ok(decoded) = serde_json::from_str::<ControlRequest>(&json) else {
                return Err(TestCaseError::fail("ControlRequest deserialize failed"));
            };
            prop_assert_eq!(decoded, req);
        }

        let resp = ControlResponse {
            ok,
            error: err_msg,
            body: Some(serde_json::json!({"status": "checked"})),
        };
        let Ok(json) = serde_json::to_string(&resp) else {
            return Err(TestCaseError::fail("ControlResponse serialize failed"));
        };
        let Ok(decoded) = serde_json::from_str::<ControlResponse>(&json) else {
            return Err(TestCaseError::fail("ControlResponse deserialize failed"));
        };
        prop_assert_eq!(decoded, resp);
    }

    #[test]
    fn opt_out_list_sorted_deduplicated_and_json_roundtrip(
        author_bytes in any::<[u8; 32]>(),
        worlds in proptest::collection::vec("[a-z][a-z0-9_-]{1,12}", 0..12),
    ) {
        let author = to_lower_hex(&author_bytes);
        prop_assert!(OptOutList::new("not-a-hex-key").is_err());

        let Ok(mut list) = OptOutList::new(&author) else {
            return Err(TestCaseError::fail("valid author key rejected by OptOutList::new"));
        };
        prop_assert_eq!(list.schema_version, OPT_OUT_SCHEMA_VERSION);

        let mut expected = BTreeSet::new();
        for w in &worlds {
            list.opt_out(w);
            list.opt_out(w);
            expected.insert(w.clone());
        }
        let expected_vec: Vec<String> = expected.iter().cloned().collect();
        prop_assert_eq!(&list.worlds, &expected_vec);

        let Ok(json) = list.to_json() else {
            return Err(TestCaseError::fail("OptOutList::to_json failed"));
        };
        let Some(roundtripped) = OptOutList::from_json(&json) else {
            return Err(TestCaseError::fail("OptOutList::from_json returned None"));
        };
        prop_assert_eq!(&roundtripped, &list);

        for w in &worlds {
            prop_assert!(list.is_opted_out(w));
            list.opt_in(w);
            prop_assert!(!list.is_opted_out(w));
        }
        prop_assert!(list.worlds.is_empty());
    }

    #[test]
    fn creator_endpoint_fail_closed_auth_and_indistinguishable_opt_out(
        author_bytes in any::<[u8; 32]>(),
        other_bytes in any::<[u8; 32]>(),
        j1 in 0u64..1_000_000u64,
        j2 in 0u64..1_000_000u64,
        r1 in 0u64..1_000_000u64,
        r2 in 0u64..1_000_000u64,
    ) {
        prop_assume!(author_bytes != other_bytes);
        let author = to_lower_hex(&author_bytes);
        let other = to_lower_hex(&other_bytes);

        let w1 = arb_world_row("world-alpha".to_owned(), j1, 1, r1);
        let w2 = arb_world_row("world-beta".to_owned(), j2, 2, r2);
        let dashboard = AuthorDashboard {
            schema_version: DASHBOARD_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms: 42_000,
            worlds: vec![w1, w2],
            queue: QueueCounts::default(),
            totals: DashboardTotals {
                worlds: 2,
                joins_issued: j1.saturating_add(j2),
                joins_revoked: 3,
                program_runs: r1.saturating_add(r2),
                draft_programs: 2,
                published_programs: 4,
            },
        };

        let Ok(mut opt_out) = OptOutList::new(&author) else {
            return Err(TestCaseError::fail("OptOutList::new failed"));
        };
        opt_out.opt_out("world-beta");

        prop_assert!(matches!(
            serve(&dashboard, None, &opt_out),
            Err(EndpointError::Unauthenticated)
        ));

        let wrong_author = CallerAuth {
            author: other,
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dashboard, Some(&wrong_author), &opt_out),
            Err(EndpointError::NotAuthor)
        ));

        for forbidden_role in [EndpointRole::Moderator, EndpointRole::Visitor] {
            let caller = CallerAuth {
                author: author.clone(),
                role: forbidden_role,
            };
            prop_assert!(matches!(
                serve(&dashboard, Some(&caller), &opt_out),
                Err(EndpointError::WrongRole { .. })
            ), "assertion failed");
        }

        let valid_caller = CallerAuth {
            author,
            role: EndpointRole::Author,
        };
        let Ok(view) = serve(&dashboard, Some(&valid_caller), &opt_out) else {
            return Err(TestCaseError::fail("authorized serve failed"));
        };
        prop_assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
        prop_assert_eq!(view.totals.worlds, 1);
        prop_assert_eq!(view.totals.joins_issued, j1);
        prop_assert_eq!(view.totals.program_runs, r1);
        prop_assert!(view.world("world-alpha").is_some());
        prop_assert!(view.world("world-beta").is_none());

        let Ok(view_json) = view.to_json() else {
            return Err(TestCaseError::fail("EndpointView::to_json failed"));
        };
        prop_assert_eq!(EndpointView::from_json(&view_json), Some(view));

        prop_assert_eq!(
            served_world_ids(&dashboard, &opt_out),
            vec!["world-alpha".to_owned()]
        );

        prop_assert!(serve_world(&dashboard, Some(&valid_caller), &opt_out, "world-alpha").is_ok());
        prop_assert!(matches!(
            serve_world(&dashboard, Some(&valid_caller), &opt_out, "world-beta"),
            Err(EndpointError::WorldNotServed)
        ));
        prop_assert!(matches!(
            serve_world(&dashboard, Some(&valid_caller), &opt_out, "world-missing"),
            Err(EndpointError::WorldNotServed)
        ));
    }
}
