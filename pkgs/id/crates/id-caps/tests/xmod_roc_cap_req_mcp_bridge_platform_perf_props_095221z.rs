//! Cross-module property-based invariant tests for `roc_cap_req`, `mcp_bridge`,
//! and `platform_performance`.
//!
//! Run 99 (`095221z`) additive test suite covering closed Roc capability
//! declarations, authority-free MCP bridge session pinning and frame
//! translation, and Ed25519-signed platform performance evidence budgets.

use std::collections::BTreeMap;
use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause, ParamVal};
use id_caps::cap_profile::CapName;
use id_caps::declaration::ProviderIdentity;
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, v1_tool_definitions,
};
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    InsufficientPerformanceSampling, PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus,
    PerformanceEvidenceRefusal, PerformanceEvidenceStatus, PerformanceLimitDimension,
    PerformanceSamplingFloor, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_fixture_update_budget, assess_sampled_fixture_update_budget, assess_update_budget,
    classify_performance_evidence,
};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::world_caps::PurityLevel;
use proptest::prelude::*;
use serde_json::json;

fn make_doc(required_caps: &[&str], optional_caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(
            required_caps
                .iter()
                .map(|cap| CapExpr::atom(*cap))
                .collect(),
        ),
        optional: optional_caps
            .iter()
            .enumerate()
            .map(|(idx, cap)| OptionalClause {
                id: format!("opt_{idx}"),
                expr: CapExpr::atom(*cap),
                degrade_note: None,
            })
            .collect(),
    }
}

fn decode_lowercase_hex(hex: &str) -> Option<Vec<u8>> {
    let bytes = hex.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = match pair[0] {
            b'0'..=b'9' => pair[0] - b'0',
            b'a'..=b'f' => pair[0] - b'a' + 10,
            _ => return None,
        };
        let lo = match pair[1] {
            b'0'..=b'9' => pair[1] - b'0',
            b'a'..=b'f' => pair[1] - b'a' + 10,
            _ => return None,
        };
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn make_signed_declaration(seed: [u8; 32]) -> (SigningKey, SignedPlatformDeclaration) {
    let key = SigningKey::from_bytes(&seed);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let decl = SignedPlatformDeclaration::sign(
        gemini_platform_declaration(identity, 1, 1_700_000_000),
        &key,
    );
    (key, decl)
}

#[allow(clippy::too_many_arguments)]
fn make_evidence(
    decl: &SignedPlatformDeclaration,
    fixture_digest: String,
    host_profile: String,
    min_ups: u64,
    sample_count: u32,
    window_ms: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: decl.declaration.digest(),
        guest: "roc-world-example".to_owned(),
        guest_version: "sha256:guest-fixture-v1".to_owned(),
        runtime: "roc-wasm".to_owned(),
        runtime_version: "1.0.0".to_owned(),
        fixture: "ecs-entity-query".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest,
        entity_count: 10_000,
        update_count: 100_000,
        query_profile: vec!["position.iter".to_owned(), "velocity.get".to_owned()],
        component_access: vec!["position:read".to_owned(), "velocity:read".to_owned()],
        host_profile,
        cpu_model: "Example CPU".to_owned(),
        cpu_cores: 8,
        memory_bytes: 16 * 1024 * 1024 * 1024,
        os_release: "linux-6.1".to_owned(),
        minimum_updates_per_second: min_ups,
        sample_count,
        measurement_window_ms: window_ms,
    }
}

fn hex64_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(b"0123456789abcdef".to_vec()), 64)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_else(|_| "0".repeat(64)))
}

proptest! {
    #[test]
    fn prop_roc_cap_req_compose_matches_req_and_result_tag_bijection(
        req_caps in prop::collection::vec(prop::sample::select(vec!["time.now", "random.u64"]), 1..10),
        opt_caps in prop::collection::vec(prop::sample::select(vec!["time.now", "random.u64"]), 0..6),
    ) {
        let doc = make_doc(&req_caps, &opt_caps);
        let Ok(cap_req) = generate_cap_req(&doc, PurityLevel::UnscopedImpure) else {
            return Err(TestCaseError::fail("generate_cap_req should succeed for scalar caps"));
        };
        let Ok(cap_result) = generate_cap_result(&doc, PurityLevel::UnscopedImpure) else {
            return Err(TestCaseError::fail("generate_cap_result should succeed for scalar caps"));
        };
        let Ok(Some(decls)) = compose_capability_declarations(&doc, PurityLevel::UnscopedImpure) else {
            return Err(TestCaseError::fail("compose_capability_declarations should return Some"));
        };

        prop_assert_eq!(&decls.cap_req, &cap_req);
        prop_assert_eq!(&decls.cap_result, &cap_result);
        prop_assert!(decls.cap_result.contains("Refused({ code : Str })"), "expected condition to hold");

        for name in ["time.now", "random.u64"] {
            let Ok(cap) = CapName::parse(name) else {
                return Err(TestCaseError::fail("known cap name must parse"));
            };
            let present = req_caps.contains(&name) || opt_caps.contains(&name);
            prop_assert!(request_tag_name(cap).starts_with("Req"));
            prop_assert!(result_tag_name(cap).starts_with("Got"));
            prop_assert_eq!(decls.has_request_tag(cap), present);
            prop_assert_eq!(decls.has_result_tag(cap), present);
        }
    }

    #[test]
    fn prop_roc_cap_req_purity_gate_and_empty_pure_omission(
        caps in prop::collection::vec(
            prop::sample::select(vec!["time.now", "random.u64", "http.fetch", "chat.history"]),
            1..8,
        ),
    ) {
        let doc = make_doc(&caps, &[]);
        prop_assert!(generate_cap_req(&doc, PurityLevel::L1Pure).is_err());
        prop_assert!(generate_cap_result(&doc, PurityLevel::L1Pure).is_err());
        prop_assert!(compose_capability_declarations(&doc, PurityLevel::L1Pure).is_err());

        let empty = make_doc(&[], &[]);
        let Ok(pure_req) = generate_cap_req(&empty, PurityLevel::L1Pure) else {
            return Err(TestCaseError::fail("empty pure req must succeed"));
        };
        let Ok(pure_res) = generate_cap_result(&empty, PurityLevel::L1Pure) else {
            return Err(TestCaseError::fail("empty pure result must succeed"));
        };
        let Ok(pure_composed) = compose_capability_declarations(&empty, PurityLevel::L1Pure) else {
            return Err(TestCaseError::fail("empty pure compose must succeed"));
        };
        prop_assert!(pure_req.is_empty());
        prop_assert!(pure_res.is_empty());
        prop_assert!(pure_composed.is_none());

        prop_assert!(generate_cap_req(&empty, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(generate_cap_result(&empty, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(compose_capability_declarations(&empty, PurityLevel::UnscopedImpure).is_err());
    }

    #[test]
    fn prop_roc_cap_req_scoped_or_choice_expr_always_fails_closed(
        key in "[a-z][a-z0-9_]{0,12}",
        val in "[a-zA-Z0-9._/-]{1,20}",
        use_prefer in any::<bool>(),
    ) {
        let mut params = BTreeMap::new();
        params.insert(key, ParamVal::Str(val));
        let scoped_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("time.now", params),
            optional: vec![],
        };
        prop_assert!(generate_cap_req(&scoped_doc, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(generate_cap_result(&scoped_doc, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(compose_capability_declarations(&scoped_doc, PurityLevel::UnscopedImpure).is_err());

        let items = vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")];
        let choice_expr = if use_prefer {
            CapExpr::Prefer(items)
        } else {
            CapExpr::AnyOf(items)
        };
        let choice_doc = CapRequirementsDoc {
            schema_version: 1,
            required: choice_expr,
            optional: vec![],
        };
        prop_assert!(generate_cap_req(&choice_doc, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(generate_cap_result(&choice_doc, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(compose_capability_declarations(&choice_doc, PurityLevel::UnscopedImpure).is_err());
    }

    #[test]
    fn prop_mcp_bridge_definition_pin_tamper_terminates_irreversibly(
        idx in 0usize..7usize,
        field in 0u8..3u8,
        suffix in "[a-z0-9]{1,8}",
    ) {
        let orig = v1_tool_definitions();
        let Ok(mut session) = BridgeSession::start(&orig) else {
            return Err(TestCaseError::fail("BridgeSession::start should succeed"));
        };
        prop_assert!(!session.is_terminated());
        prop_assert!(session.verify_definitions(&orig).is_ok());

        let mut tampered = orig.clone();
        match field {
            0 => tampered[idx].name.push_str(&suffix),
            1 => tampered[idx].command.push_str(&suffix),
            _ => tampered[idx].ceiling.push_str(&suffix),
        }

        let res = session.verify_definitions(&tampered);
        match res {
            Err(BridgeError::DefinitionChanged { expected, actual }) => {
                prop_assert_eq!(expected, session.pinned_definition_hash());
                prop_assert_ne!(expected, actual);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected DefinitionChanged, got {other:?}"
                )));
            }
        }
        prop_assert!(session.is_terminated());
        prop_assert!(session.verify_definitions(&orig).is_err());
        prop_assert_eq!(
            session.tool_action("world.join", &json!({"capability": "cap-tok"})),
            Err(BridgeError::Terminated)
        );
    }

    #[test]
    fn prop_mcp_bridge_forbidden_and_unknown_tools_always_refused(
        forbidden_idx in 0usize..5usize,
        unknown_suffix in "[a-z0-9_-]{1,16}",
        cap in "[a-zA-Z0-9._-]{1,24}",
    ) {
        let defs = v1_tool_definitions();
        let Ok(mut session) = BridgeSession::start(&defs) else {
            return Err(TestCaseError::fail("BridgeSession::start should succeed"));
        };
        let forbidden = FORBIDDEN_TOOL_NAMES[forbidden_idx];
        let unknown = format!("custom.unknown.{unknown_suffix}");

        prop_assert_eq!(
            session.tool_action(forbidden, &json!({})),
            Err(BridgeError::UnknownTool {
                name: forbidden.to_owned()
            })
        );
        prop_assert_eq!(
            session.tool_action(&unknown, &json!({})),
            Err(BridgeError::UnknownTool {
                name: unknown.clone()
            })
        );
        prop_assert!(!session.is_joined());
        prop_assert!(!session.is_terminated());

        prop_assert!(
            session
                .tool_action("world.join", &json!({"capability": cap}))
                .is_ok()
        , "expected condition to hold");
        prop_assert_eq!(
            session.tool_action(forbidden, &json!({})),
            Err(BridgeError::UnknownTool {
                name: forbidden.to_owned()
            })
        );
        prop_assert_eq!(
            session.tool_action(&unknown, &json!({})),
            Err(BridgeError::UnknownTool { name: unknown })
        );
        prop_assert!(session.is_joined());
        prop_assert!(!session.is_terminated());
    }

    #[test]
    fn prop_mcp_bridge_join_leave_lifecycle_and_preflight_forwarding(
        cap in "[a-zA-Z0-9._-]{1,32}",
        after in prop::option::of(any::<u64>()),
        mod_hash in prop::option::of("[a-f0-9]{8,16}"),
        rel_id in prop::option::of("[a-z0-9._-]{4,16}"),
    ) {
        let defs = v1_tool_definitions();
        let Ok(mut session) = BridgeSession::start(&defs) else {
            return Err(TestCaseError::fail("BridgeSession::start should succeed"));
        };

        for tool in [
            "world.leave",
            "screen.subscribe",
            "screen.read",
            "chat.post",
            "object.inspect",
            "program.invoke",
        ] {
            prop_assert_eq!(
                session.tool_action(tool, &json!({})),
                Err(BridgeError::NotJoined { tool })
            );
        }

        let mut args = json!({ "capability": cap });
        if let Some(a) = after {
            args["after"] = json!(a);
        }
        if let Some(ref mh) = mod_hash {
            args["expected_module_hash"] = json!(mh);
        }
        if let Some(ref ri) = rel_id {
            args["expected_release_identity"] = json!(ri);
        }

        let Ok(ToolAction::SendFrame(frame)) = session.tool_action("world.join", &args) else {
            return Err(TestCaseError::fail("world.join should return SendFrame"));
        };
        prop_assert!(session.is_joined());
        prop_assert_eq!(frame.get("type").and_then(serde_json::Value::as_str), Some("join"));
        prop_assert_eq!(
            frame.get("capability").and_then(serde_json::Value::as_str),
            Some(cap.as_str())
        );
        prop_assert_eq!(
            frame.get("agent_profile").and_then(serde_json::Value::as_bool),
            Some(true)
        );
        prop_assert_eq!(
            frame.get("expected_module_hash").and_then(serde_json::Value::as_str),
            mod_hash.as_deref()
        );
        prop_assert_eq!(
            frame.get("expected_release_identity").and_then(serde_json::Value::as_str),
            rel_id.as_deref()
        );

        prop_assert_eq!(
            session.tool_action("world.join", &json!({"capability": "second"})),
            Err(BridgeError::AlreadyJoined)
        );
        prop_assert_eq!(
            session.tool_action("world.leave", &json!({})),
            Ok(ToolAction::Close)
        );
        prop_assert!(!session.is_joined());
        prop_assert!(!session.is_subscribed());
    }

    #[test]
    fn prop_mcp_bridge_observe_and_screen_read_drains_changes_and_tracks_objects(
        screen in "[a-zA-Z0-9 _-]{1,40}",
        rev in 1u64..10_000u64,
        chat_msg in "[a-zA-Z0-9 _-]{1,32}",
        entity_id in "[a-z0-9_-]{1,16}",
    ) {
        let defs = v1_tool_definitions();
        let Ok(mut session) = BridgeSession::start(&defs) else {
            return Err(TestCaseError::fail("BridgeSession::start should succeed"));
        };
        prop_assert!(
            session
                .tool_action("world.join", &json!({"capability": "cap"}))
                .is_ok()
        , "expected condition to hold");

        session.observe_frame(&json!({
            "type": "view",
            "view_revision": rev,
            "data": screen,
        }));
        prop_assert_eq!(session.screen_text(), Some(screen.as_str()));
        prop_assert_eq!(session.view_revision(), rev);

        session.observe_frame(&json!({
            "type": "semantic_diff",
            "view_revision": rev + 1,
            "changes": [
                { "kind": "chat_posted", "text": chat_msg },
                { "kind": "object_changed", "entity_ref": entity_id, "state": "ok" }
            ]
        }));
        prop_assert_eq!(session.view_revision(), rev + 1);
        prop_assert_eq!(session.pending_changes().len(), 2);

        let Ok(ToolAction::Local(rendered)) = session.tool_action("screen.read", &json!({})) else {
            return Err(TestCaseError::fail("screen.read must return Local"));
        };
        prop_assert!(rendered.contains(&screen));
        prop_assert!(rendered.contains(&chat_msg));
        prop_assert!(session.pending_changes().is_empty());
        prop_assert_eq!(session.screen_text(), Some(screen.as_str()));

        let Ok(ToolAction::Local(inspected)) = session.tool_action(
            "object.inspect",
            &json!({"entity_ref": entity_id}),
        ) else {
            return Err(TestCaseError::fail("object.inspect must return Local"));
        };
        prop_assert!(inspected.contains("object_changed"));
        prop_assert!(inspected.contains(&entity_id));
    }

    #[test]
    fn prop_mcp_bridge_program_invoke_hex_encoding_roundtrip(
        program in "[a-z0-9._-]{1,20}",
        object in "[a-z0-9._-]{1,20}",
        payload in ".*",
        rev in prop::option::of(any::<u64>()),
    ) {
        let defs = v1_tool_definitions();
        let Ok(mut session) = BridgeSession::start(&defs) else {
            return Err(TestCaseError::fail("BridgeSession::start should succeed"));
        };
        prop_assert!(
            session
                .tool_action("world.join", &json!({"capability": "cap"}))
                .is_ok()
        , "expected condition to hold");

        let mut args = json!({
            "program": program,
            "object": object,
            "arguments": payload,
        });
        if let Some(r) = rev {
            args["screen_revision"] = json!(r);
        }

        let Ok(ToolAction::SendFrame(frame)) = session.tool_action("program.invoke", &args) else {
            return Err(TestCaseError::fail("program.invoke must return SendFrame"));
        };
        prop_assert_eq!(frame.get("type").and_then(serde_json::Value::as_str), Some("input"));
        let Some(hex) = frame.get("data_hex").and_then(serde_json::Value::as_str) else {
            return Err(TestCaseError::fail("input frame must contain data_hex"));
        };
        prop_assert_eq!(hex.len(), payload.len() * 2);
        let decoded_hex = decode_lowercase_hex(hex);
        prop_assert_eq!(decoded_hex.as_deref(), Some(payload.as_bytes()));
        prop_assert_eq!(
            frame.get("screen_revision").and_then(serde_json::Value::as_u64),
            rev
        );
    }

    #[test]
    fn prop_platform_performance_signature_binding_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        fixture_digest in hex64_strategy(),
        host_profile in "[a-z0-9_-]{1,20}",
        min_ups in 1u64..1_000_000u64,
        sample_count in 1u32..500u32,
        window_ms in 1u64..60_000u64,
        flip_byte in 0usize..64usize,
        bad_version in 2u32..100u32,
    ) {
        let (key, decl) = make_signed_declaration(seed);
        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );

        let ev = make_evidence(&decl, fixture_digest, host_profile, min_ups, sample_count, window_ms);
        let signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);
        prop_assert_eq!(signed.verify_for(&decl), Ok(()));
        prop_assert!(matches!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(_))
        ));

        let mut bad_sig = signed.clone();
        bad_sig.signature[flip_byte] ^= 0x01;
        prop_assert_eq!(
            bad_sig.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );

        let mut tampered_payload = signed;
        tampered_payload.evidence.minimum_updates_per_second = min_ups.saturating_add(1);
        prop_assert_eq!(
            tampered_payload.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );

        let mut bad_ver = ev;
        bad_ver.format_version = bad_version;
        let signed_bad_ver = SignedPlatformPerformanceEvidence::sign(bad_ver, &key);
        prop_assert_eq!(
            signed_bad_ver.verify_for(&decl),
            Err(PerformanceEvidenceRefusal::UnsupportedFormat(bad_version))
        );
    }

    #[test]
    fn prop_platform_performance_budget_and_sampling_floor_monotonicity(
        seed in any::<[u8; 32]>(),
        fixture_digest in hex64_strategy(),
        other_digest in hex64_strategy(),
        host_profile in "[a-z0-9_-]{1,16}",
        obs_ups in 1u64..100_000u64,
        req_ups in 1u64..100_000u64,
        obs_samples in 1u32..100u32,
        floor_samples in 1u32..100u32,
        obs_window in 1u64..10_000u64,
        floor_window in 1u64..10_000u64,
    ) {
        let (key, decl) = make_signed_declaration(seed);
        let ev = make_evidence(
            &decl,
            fixture_digest.clone(),
            host_profile.clone(),
            obs_ups,
            obs_samples,
            obs_window,
        );
        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);

        let budget = assess_update_budget(&decl, Some(&signed), &host_profile, req_ups);
        if obs_ups >= req_ups {
            prop_assert!(budget.meets_budget());
            prop_assert_eq!(
                budget.clone(),
                PerformanceBudgetStatus::MeetsBudget {
                    required_updates_per_second: req_ups,
                    observed_updates_per_second: obs_ups,
                }
            );
        } else {
            prop_assert!(!budget.meets_budget());
            prop_assert_eq!(
                budget.clone(),
                PerformanceBudgetStatus::BelowBudget {
                    required_updates_per_second: req_ups,
                    observed_updates_per_second: obs_ups,
                    limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                }
            );
        }

        if other_digest != fixture_digest {
            prop_assert_eq!(
                assess_fixture_update_budget(&decl, Some(&signed), &host_profile, &other_digest, req_ups),
                PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::FixtureDigestMismatch {
                    expected: other_digest,
                    observed: fixture_digest.clone(),
                })
            );
        }

        let Some(min_samples) = NonZeroU32::new(floor_samples) else {
            return Err(TestCaseError::fail("floor_samples is >= 1"));
        };
        let Some(min_window) = NonZeroU64::new(floor_window) else {
            return Err(TestCaseError::fail("floor_window is >= 1"));
        };
        let floor = PerformanceSamplingFloor {
            samples: min_samples,
            window_ms: min_window,
        };
        let sampled = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            &host_profile,
            &fixture_digest,
            req_ups,
            floor,
        );
        if obs_samples < floor_samples || obs_window < floor_window {
            prop_assert_eq!(
                sampled,
                Err(InsufficientPerformanceSampling {
                    observed_samples: obs_samples,
                    observed_window_ms: obs_window,
                })
            );
        } else {
            prop_assert_eq!(sampled, Ok(budget));
        }
    }
}
