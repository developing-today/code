//! Cross-module property-based tests for `id-caps`:
//! `mcp_bridge`, `conformance_kit`, and `query_ceiling`.
//!
//! Producer run telemetry:
//! - Active model: `Gemini` (runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): `2026-12-25T14:52:55Z`
//! - Run timestamp (`America/Chicago`): `2026-12-25T08:52:55-06:00`
//! - Randomization seed: `Gemini|2026-12-25T14:52:55Z|2026-12-25T08:52:55-06:00`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::conformance_kit::{ConformanceSuite, run_core_conformance_kit};
use id_caps::declaration::ProviderIdentity;
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, v1_tool_definitions,
};
use id_caps::platform_declaration::{gemini_platform_declaration, roc_world_platform_declaration};
use id_caps::query_ceiling::{
    CeilingAttenuateError, CeilingQueryCap, CeilingServeError, serve_within_ceiling,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{
    Profile, Query, QueryError, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;
use serde_json::json;

fn graph(tag: u8) -> LogicalGraphId {
    LogicalGraphId::new([tag; 32])
}

fn envelope(tag: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [tag; 32]))
}

fn make_assertion(graph_tag: u8, rec_tag: u8, subj_byte: u8) -> StoredAssertion {
    StoredAssertion {
        record: envelope(rec_tag),
        index: 0,
        graph: graph(graph_tag),
        triple: Triple::new(
            Term::typed(1, vec![subj_byte]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    }
}

fn query_for_graph(graph_tag: u8) -> Query {
    let var_s = Variable::new("s").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_tag)),
            subject: Some(TermPattern::Var(var_s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var_s],
        limit: None,
        cursor: None,
    }
}

fn frontier(input: &str, head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new(input), InputFrontier::list(head_seq, 0))])
}

fn decode_hex(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len() % 2, 0);
    hex.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let hi = (pair[0] as char).to_digit(16).unwrap();
            let lo = (pair[1] as char).to_digit(16).unwrap();
            u8::try_from((hi << 4) | lo).unwrap()
        })
        .collect()
}

proptest! {
    /// 1. The pinned v1 MCP tool surface never exposes any forbidden tool name,
    /// and any definition drift permanently terminates the bridge session.
    #[test]
    fn mcp_bridge_v1_surface_excludes_forbidden_and_pin_terminates_permanently(
        mutate_idx in 0usize..7usize,
        suffix in "[a-z0-9_]{1,12}",
    ) {
        let defs = v1_tool_definitions();
        prop_assert_eq!(defs.len(), 7);
        let names: BTreeSet<&str> = defs.iter().map(|d| d.name.as_str()).collect();
        prop_assert_eq!(names.len(), 7);
        for forbidden in FORBIDDEN_TOOL_NAMES {
            prop_assert!(!names.contains(forbidden));
        }

        let mut session = BridgeSession::start(&defs).unwrap();
        prop_assert!(!session.is_terminated());
        prop_assert!(session.verify_definitions(&defs).is_ok());

        let mut mutated = defs.clone();
        mutated[mutate_idx].ceiling.push_str(&suffix);

        let err = session.verify_definitions(&mutated).unwrap_err();
        prop_assert!(matches!(
            err,
            BridgeError::DefinitionChanged { expected, actual } if expected != actual
        ), "expected DefinitionChanged");
        prop_assert!(session.is_terminated());

        // Even presenting the original definitions cannot revive a terminated session.
        prop_assert!(session.verify_definitions(&defs).is_err());
        prop_assert_eq!(
            session.tool_action("world.join", &json!({ "capability": "cap-1" })),
            Err(BridgeError::Terminated)
        );
    }

    /// 2. Non-join tools require an active joined session, `world.join` forwards
    /// capability/after/preflight fields and blocks double-join, and `world.leave`
    /// closes the session and clears joined/subscribed state.
    #[test]
    fn mcp_bridge_join_leave_lifecycle_and_not_joined_gate(
        cap in "[a-z0-9_-]{1,24}",
        after in prop::option::of(any::<u64>()),
        mod_hash in prop::option::of("[0-9a-f]{8,16}"),
        rel_id in prop::option::of("[a-z0-9-]{4,12}"),
    ) {
        let defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&defs).unwrap();

        for tool in [
            "world.leave",
            "screen.read",
            "screen.subscribe",
            "object.inspect",
            "program.invoke",
            "chat.post",
        ] {
            prop_assert!(matches!(
                session.tool_action(tool, &json!({})),
                Err(BridgeError::NotJoined { .. })
            ), "expected NotJoined");
        }

        let mut join_args = json!({ "capability": cap, "after": after });
        if let Some(ref h) = mod_hash {
            join_args["expected_module_hash"] = json!(h);
        }
        if let Some(ref r) = rel_id {
            join_args["expected_release_identity"] = json!(r);
        }

        let action = session.tool_action("world.join", &join_args).unwrap();
        prop_assert!(session.is_joined());
        match action {
            ToolAction::SendFrame(frame) => {
                prop_assert_eq!(frame.get("type").and_then(|v| v.as_str()), Some("join"));
                prop_assert_eq!(frame.get("capability").and_then(|v| v.as_str()), Some(cap.as_str()));
                prop_assert_eq!(frame.get("agent_profile").and_then(|v| v.as_bool()), Some(true));
                prop_assert_eq!(frame.get("after").and_then(|v| v.as_u64()), after);
                prop_assert_eq!(
                    frame.get("expected_module_hash").and_then(|v| v.as_str()),
                    mod_hash.as_deref()
                );
                prop_assert_eq!(
                    frame.get("expected_release_identity").and_then(|v| v.as_str()),
                    rel_id.as_deref()
                );
            }
            other => prop_assert!(false, "expected SendFrame, got {other:?}"),
        }

        prop_assert_eq!(
            session.tool_action("world.join", &json!({ "capability": "second" })),
            Err(BridgeError::AlreadyJoined)
        );

        session.observe_frame(&json!({ "type": "screen_subscription", "view_revision": 42 }));
        prop_assert!(session.is_subscribed());
        prop_assert_eq!(session.view_revision(), 42);

        prop_assert_eq!(session.tool_action("world.leave", &json!({})), Ok(ToolAction::Close));
        prop_assert!(!session.is_joined());
        prop_assert!(!session.is_subscribed());
    }

    /// 3. `program.invoke` encodes arbitrary UTF-8 payloads into lossless
    /// lowercase hex `input` frames, and `screen.read` renders observed views
    /// while draining `pending_changes`.
    #[test]
    fn mcp_bridge_program_invoke_hex_roundtrip_and_screen_read_drain(
        payload in ".*",
        screen in "[a-zA-Z0-9 _-]{1,40}",
        chat_msg in "[a-zA-Z0-9 _-]{1,30}",
        rev in 1u64..10_000u64,
    ) {
        let mut session = BridgeSession::start(&v1_tool_definitions()).unwrap();
        session.tool_action("world.join", &json!({ "capability": "c" })).unwrap();

        let action = session
            .tool_action(
                "program.invoke",
                &json!({
                    "program": "demo-app",
                    "object": "obj-1",
                    "arguments": payload,
                    "screen_revision": rev,
                }),
            )
            .unwrap();
        match action {
            ToolAction::SendFrame(frame) => {
                prop_assert_eq!(frame.get("type").and_then(|v| v.as_str()), Some("input"));
                prop_assert_eq!(frame.get("screen_revision").and_then(|v| v.as_u64()), Some(rev));
                let hex = frame.get("data_hex").and_then(|v| v.as_str()).unwrap();
                prop_assert_eq!(hex.len(), payload.len() * 2);
                prop_assert!(hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
                prop_assert_eq!(decode_hex(hex), payload.as_bytes());
            }
            other => prop_assert!(false, "expected SendFrame, got {other:?}"),
        }

        session.observe_frame(&json!({
            "type": "view",
            "view_revision": rev,
            "data": screen,
        }));
        session.observe_frame(&json!({
            "type": "semantic_diff",
            "view_revision": rev + 1,
            "changes": [{ "kind": "chat_posted", "text": chat_msg }],
        }));
        prop_assert_eq!(session.screen_text(), Some(screen.as_str()));
        prop_assert_eq!(session.view_revision(), rev + 1);
        prop_assert_eq!(session.pending_changes().len(), 1);

        let rendered = match session.tool_action("screen.read", &json!({})).unwrap() {
            ToolAction::Local(text) => text,
            other => {
                prop_assert!(false, "expected Local, got {other:?}");
                String::new()
            }
        };
        prop_assert!(rendered.contains(&screen));
        prop_assert!(rendered.contains(&chat_msg));
        prop_assert!(session.pending_changes().is_empty());
    }

    /// 4. Forbidden and arbitrary non-v1 tool names are always rejected with
    /// `BridgeError::UnknownTool` on an active session.
    #[test]
    fn mcp_bridge_forbidden_and_unknown_tools_always_refused(
        extra in "[a-z]{2,10}\\.[a-z]{2,10}",
    ) {
        let mut session = BridgeSession::start(&v1_tool_definitions()).unwrap();
        session.tool_action("world.join", &json!({ "capability": "c" })).unwrap();

        for forbidden in FORBIDDEN_TOOL_NAMES {
            prop_assert_eq!(
                session.tool_action(forbidden, &json!({})),
                Err(BridgeError::UnknownTool {
                    name: forbidden.to_owned()
                })
            );
        }

        let v1_names: BTreeSet<String> = v1_tool_definitions().into_iter().map(|d| d.name).collect();
        if !v1_names.contains(&extra) {
            prop_assert_eq!(
                session.tool_action(&extra, &json!({})),
                Err(BridgeError::UnknownTool { name: extra })
            );
        }
    }

    /// 5. Both built-in platform declarations pass `run_core_conformance_kit`
    /// across arbitrary provider identities, epochs, and timestamps, with exact
    /// suite/case accounting and lossless `serde_json` round-trip.
    #[test]
    fn conformance_kit_builtin_declarations_pass_and_roundtrip(
        key_byte in any::<u8>(),
        epoch in 0u64..1_000u64,
        issued_at in 1_000_000_000u64..2_000_000_000u64,
        use_gemini in any::<bool>(),
    ) {
        let id = ProviderIdentity([key_byte; 32]);
        let decl = if use_gemini {
            gemini_platform_declaration(id, epoch, issued_at)
        } else {
            roc_world_platform_declaration(id, epoch, issued_at)
        };

        let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        prop_assert!(report.all_passed());
        prop_assert_eq!(report.failed, 0);
        prop_assert_eq!(report.passed, report.total);
        prop_assert_eq!(report.results.len(), report.total);
        prop_assert!(!report.by_suite(ConformanceSuite::DeclarationMatrix).is_empty());
        prop_assert!(!report.by_suite(ConformanceSuite::C1CapabilityHonesty).is_empty());
        prop_assert!(!report.by_suite(ConformanceSuite::C3SpecializationHonesty).is_empty());
        prop_assert!(!report.by_suite(ConformanceSuite::C4PreflightExpressionOracle).is_empty());

        let expected: Vec<(ConformanceSuite, &str)> = report
            .results
            .iter()
            .map(|r| (r.suite, r.id.as_str()))
            .collect();
        prop_assert!(report.passes_exact_cases(&expected));

        let json = serde_json::to_string(&report).unwrap();
        let decoded: id_caps::conformance_kit::ConformanceReport =
            serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, report);
    }

    /// 6. `ConformanceReport::all_passed` and `passes_exact_cases` fail closed
    /// on any tampered count, failed case row, empty case ID, or missing case.
    #[test]
    fn conformance_kit_tampered_report_fails_closed(
        flip_idx in 0usize..20usize,
    ) {
        let decl = roc_world_platform_declaration(ProviderIdentity([3u8; 32]), 1, 1_700_000_000);
        let base = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        let idx = flip_idx % base.results.len();

        let mut flipped = base.clone();
        flipped.results[idx].passed = false;
        prop_assert!(!flipped.all_passed());

        let mut bad_failed = base.clone();
        bad_failed.failed = 1;
        prop_assert!(!bad_failed.all_passed());

        let mut bad_total = base.clone();
        bad_total.total = base.total + 1;
        prop_assert!(!bad_total.all_passed());

        let mut empty_report = base.clone();
        empty_report.total = 0;
        empty_report.passed = 0;
        empty_report.failed = 0;
        empty_report.results.clear();
        prop_assert!(!empty_report.all_passed());

        // Missing one case from expected matrix fails passes_exact_cases.
        let mut expected: Vec<(ConformanceSuite, &str)> = base
            .results
            .iter()
            .map(|r| (r.suite, r.id.as_str()))
            .collect();
        expected.pop();
        prop_assert!(!base.passes_exact_cases(&expected));
        // Empty case ID in expected matrix fails passes_exact_cases.
        expected.push((ConformanceSuite::DeclarationMatrix, ""));
        prop_assert!(!base.passes_exact_cases(&expected));
    }

    /// 7. `CeilingQueryCap::attenuate` enforces strict monotonicity on both
    /// expiry and freshness ceiling, refusing later expiry, raised ceiling,
    /// and incomparable frontiers with stable error codes.
    #[test]
    fn query_ceiling_monotonic_attenuation_and_refusals(
        base_exp in 100u64..10_000u64,
        new_exp in 0u64..20_000u64,
        base_seq in 10u64..1_000u64,
        new_seq in 0u64..2_000u64,
    ) {
        let q = query_for_graph(7);
        let cap = CeilingQueryCap::issue(graph(7), &q, frontier("feed", base_seq), base_exp);

        let res = cap.attenuate(new_exp, frontier("feed", new_seq));
        if new_exp > base_exp {
            prop_assert_eq!(
                &res,
                &Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: base_exp,
                    requested: new_exp,
                })
            );
            prop_assert_eq!(res.unwrap_err().code(), "cap_later_expiry");
        } else if new_seq > base_seq {
            prop_assert_eq!(&res, &Err(CeilingAttenuateError::RaisedCeiling));
            prop_assert_eq!(res.unwrap_err().code(), "cap_raised_ceiling");
        } else {
            let att = res.unwrap();
            prop_assert_eq!(att.graph, cap.graph);
            prop_assert_eq!(att.query_digest, cap.query_digest);
            prop_assert_eq!(att.expires_at, new_exp);
            prop_assert_eq!(att.ceiling, frontier("feed", new_seq));
        }

        // Incomparable input set always fails when expiry is valid.
        let incomp = cap.attenuate(base_exp, frontier("other-feed", 0));
        prop_assert_eq!(&incomp, &Err(CeilingAttenuateError::IncomparableCeiling));
        prop_assert_eq!(incomp.unwrap_err().code(), "cap_incomparable_ceiling");
    }

    /// 8. `CeilingQueryCap` expiry/TTL arithmetic and `serve_within_ceiling`
    /// pre-engine refusal precedence (`Expired` > `DigestMismatch` >
    /// `AboveCeiling` / `IncomparableFrontier`).
    #[test]
    fn query_ceiling_ttl_and_serve_refusal_precedence(
        expires_at in 10u64..10_000u64,
        now in 0u64..20_000u64,
        ceiling_seq in 5u64..500u64,
    ) {
        let q7 = query_for_graph(7);
        let q8 = query_for_graph(8);
        let cap = CeilingQueryCap::issue(graph(7), &q7, frontier("feed", ceiling_seq), expires_at);
        let snap = Snapshot::new(vec![make_assertion(7, 1, 10), make_assertion(8, 2, 20)]);

        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));
        prop_assert_eq!(cap.remaining_ttl_secs(now) == 0, cap.is_expired(now));
        prop_assert!(cap.matches_query(&q7));
        prop_assert!(!cap.matches_query(&q8));

        if now >= expires_at {
            // Even with a mismatched query and above-ceiling frontier, Expired wins first.
            let err = serve_within_ceiling(
                &cap,
                &q8,
                &snap,
                &frontier("feed", ceiling_seq + 1),
                &Profile::INITIAL,
                now,
            )
            .unwrap_err();
            prop_assert_eq!(err, CeilingServeError::Expired);
            prop_assert!(err.is_cap_refusal());
            prop_assert!(!err.is_frontier_refusal());
            prop_assert_eq!(err.class(), "cap_expired");
        } else {
            // DigestMismatch beats AboveCeiling.
            let err = serve_within_ceiling(
                &cap,
                &q8,
                &snap,
                &frontier("feed", ceiling_seq + 1),
                &Profile::INITIAL,
                now,
            )
            .unwrap_err();
            prop_assert_eq!(err, CeilingServeError::DigestMismatch);
            prop_assert!(err.is_cap_refusal());
            prop_assert_eq!(err.class(), "cap_digest_mismatch");

            // Incomparable frontier is refused before engine runs.
            let err_inc = serve_within_ceiling(
                &cap,
                &q7,
                &snap,
                &frontier("other", 0),
                &Profile::INITIAL,
                now,
            )
            .unwrap_err();
            prop_assert_eq!(err_inc, CeilingServeError::IncomparableFrontier);
            prop_assert!(err_inc.is_cap_refusal());
            prop_assert!(err_inc.is_frontier_refusal());
        }
    }

    /// 9. `serve_within_ceiling` admits reads at or below the ceiling, isolates
    /// the authorized graph from sibling graphs in the same snapshot, and
    /// refuses snapshots above the ceiling or queries naming another graph.
    #[test]
    fn query_ceiling_serves_within_ceiling_and_isolates_graph(
        ceiling_seq in 10u64..500u64,
        snap_seq in 0u64..1_000u64,
        g_auth in 1u8..120u8,
    ) {
        let g_other = g_auth.wrapping_add(1);
        let q_auth = query_for_graph(g_auth);
        let cap = CeilingQueryCap::issue(graph(g_auth), &q_auth, frontier("feed", ceiling_seq), 1_000);
        let snap = Snapshot::new(vec![
            make_assertion(g_auth, 1, 11),
            make_assertion(g_other, 2, 22),
        ]);

        let snap_f = frontier("feed", snap_seq);
        prop_assert_eq!(cap.admits(&snap_f), snap_seq <= ceiling_seq);

        let res = serve_within_ceiling(&cap, &q_auth, &snap, &snap_f, &Profile::INITIAL, 500);
        if snap_seq <= ceiling_seq {
            let page = res.unwrap();
            prop_assert_eq!(page.rows.len(), 1);
            prop_assert!(page.complete);
        } else {
            let err = res.unwrap_err();
            prop_assert_eq!(err, CeilingServeError::AboveCeiling);
            prop_assert!(err.is_frontier_refusal());
        }

        // A cap issued for a query targeting g_other while scoped to g_auth is refused by engine.
        let q_wrong_graph = query_for_graph(g_other);
        let mismatched_cap = CeilingQueryCap::issue(
            graph(g_auth),
            &q_wrong_graph,
            frontier("feed", ceiling_seq),
            1_000,
        );
        let err = serve_within_ceiling(
            &mismatched_cap,
            &q_wrong_graph,
            &snap,
            &frontier("feed", ceiling_seq),
            &Profile::INITIAL,
            500,
        )
        .unwrap_err();
        prop_assert!(matches!(
            err,
            CeilingServeError::Query(QueryError::UnauthorizedGraph)
        ));
        prop_assert!(!err.is_cap_refusal());
    }

    /// 10. Cross-module pipeline invariant: a conformant platform declaration,
    /// pinned MCP bridge session, and attenuated `CeilingQueryCap` preserve
    /// their security boundaries simultaneously.
    #[test]
    fn xmod_mcp_bridge_conformance_and_query_ceiling_pipeline(
        key_byte in any::<u8>(),
        base_seq in 20u64..200u64,
        att_delta in 0u64..20u64,
        payload in "[a-z0-9_-]{1,20}",
    ) {
        let decl = roc_world_platform_declaration(ProviderIdentity([key_byte; 32]), 2, 1_700_000_000);
        let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        prop_assert!(report.all_passed());

        let mut bridge = BridgeSession::start(&v1_tool_definitions()).unwrap();
        let digest = decl.digest();
        bridge
            .tool_action(
                "world.join",
                &json!({
                    "capability": "join-cap",
                    "expected_module_hash": digest,
                }),
            )
            .unwrap();
        let invoke = bridge
            .tool_action(
                "program.invoke",
                &json!({
                    "program": "query-app",
                    "object": "graph-7",
                    "arguments": payload,
                }),
            )
            .unwrap();
        prop_assert!(matches!(invoke, ToolAction::SendFrame(_)));

        let q = query_for_graph(7);
        let root_cap = CeilingQueryCap::issue(graph(7), &q, frontier("feed", base_seq), 2_000);
        let att_seq = base_seq - att_delta;
        let att_cap = root_cap.attenuate(1_500, frontier("feed", att_seq)).unwrap();
        let snap = Snapshot::new(vec![make_assertion(7, 1, 99)]);

        let page = serve_within_ceiling(
            &att_cap,
            &q,
            &snap,
            &frontier("feed", att_seq),
            &Profile::INITIAL,
            1_000,
        )
        .unwrap();
        prop_assert_eq!(page.rows.len(), 1);
    }
}
