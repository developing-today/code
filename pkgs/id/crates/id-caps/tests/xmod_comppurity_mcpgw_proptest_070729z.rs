//! Cross-module property-based tests for `composition_purity` and `mcp_gateway`.
//!
//! Run telemetry:
//! - Active Model: Gemini (the runtime exposes only the generic name Gemini)
//! - Timestamp (UTC): 2026-12-25T07:07:29Z
//! - Timestamp (America/Chicago): 2026-12-25T01:07:29-06:00
//! - Seed: `Gemini|2026-12-25T07:07:29Z|2026-12-25T01:07:29-06:00`
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION, check_cross_boundary_call,
    evaluate,
};
use id_caps::mcp_attach::{
    McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS,
    STATUS_TOOL, alias_for,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;
use serde_json::{Value, json};

struct NoopResolver;
impl McpPublicationResolver for NoopResolver {
    fn resolve(&self, _target: &str) -> McpResolution {
        McpResolution::Unresolved {
            reason: "noop".to_owned(),
        }
    }
}

struct NoopClient;
impl McpEndpointClient for NoopClient {
    fn list_tools(&self, _endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(Vec::new())
    }

    fn call_tool(
        &self,
        _endpoint: &str,
        _tool: &str,
        _arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Err(McpUpstreamError::Transport("noop".to_owned()))
    }
}

fn known_cap() -> impl Strategy<Value = String> {
    let names: Vec<String> = PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|m| m.name.to_owned())
        .filter(|n| n != "RegistryProbe")
        .collect();
    prop::sample::select(names)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn capability_profile_upsert_is_commutative_and_idempotent(
        a_names in prop::collection::btree_set(known_cap(), 0..5),
        b_names in prop::collection::btree_set(known_cap(), 0..5),
    ) {
        let pa = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &a_names);
        let pb = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &b_names);

        prop_assert_eq!(pa.total_count(), pa.pure_count() + pa.impure_count());
        prop_assert_eq!(pa.is_empty(), pa.total_count() == 0);

        // Idempotence: pa.upsert(&pa) == pa
        prop_assert_eq!(pa.upsert(&pa), pa.clone());

        // Commutativity: pa.upsert(&pb) == pb.upsert(&pa)
        prop_assert_eq!(pa.upsert(&pb), pb.upsert(&pa));

        // Identity element: empty_pure()
        let empty = CapabilityProfile::empty_pure();
        prop_assert!(empty.is_pure());
        prop_assert!(empty.is_empty());
        prop_assert_eq!(pa.upsert(&empty), pa);
    }

    #[test]
    fn composition_mode_embed_isolates_and_integrate_unifies(
        parent_caps in prop::collection::btree_set(known_cap(), 0..4),
        child_caps in prop::collection::btree_set(known_cap(), 0..4),
        src_app in "[a-z][a-z0-9_-]{2,12}",
        dst_app in "[a-z][a-z0-9_-]{2,12}",
        cap in known_cap(),
    ) {
        let p = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_caps);
        let c = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);

        let emb = evaluate(CompositionMode::Embed, &p, &c, &PROVIDER_REGISTRY);
        prop_assert!(emb.mode.is_embed());
        prop_assert!(!emb.mode.is_integrate());
        prop_assert_eq!(emb.mode.as_str(), "embed");
        prop_assert!(emb.is_isolated());
        prop_assert!(!emb.is_unified());
        prop_assert_eq!(emb.parent_effective, p.clone());
        prop_assert_eq!(emb.child_effective, c.clone());

        let intg = evaluate(CompositionMode::Integrate, &p, &c, &PROVIDER_REGISTRY);
        prop_assert!(intg.mode.is_integrate());
        prop_assert_eq!(intg.mode.as_str(), "integrate");
        prop_assert!(!intg.is_isolated());
        prop_assert!(intg.is_unified());
        prop_assert_eq!(intg.unified, Some(p.upsert(&c)));

        // Cross-boundary call is refused under Embed and permitted under Integrate.
        let emb_call = check_cross_boundary_call(CompositionMode::Embed, &src_app, &dst_app, &cap);
        prop_assert!(matches!(
            emb_call,
            Err(ref refusal) if refusal.code == ISOLATION_BOUNDARY_VIOLATION
        ));
        let int_call = check_cross_boundary_call(CompositionMode::Integrate, &src_app, &dst_app, &cap);
        prop_assert!(int_call.is_ok());
    }

    #[test]
    fn mcp_gateway_alias_and_jsonrpc_handshake_invariants(
        target in "[a-zA-Z0-9._:/-]{1,40}",
        req_id in 1i64..10_000i64,
        admin_tools in any::<bool>(),
    ) {
        let a1 = alias_for(&target);
        let a2 = alias_for(&target);
        prop_assert_eq!(&a1, &a2);
        prop_assert!(!a1.is_empty());

        let mut gw = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(NoopResolver),
            Box::new(NoopClient),
            admin_tools,
        );
        let _ = gw.tick();

        // Malformed JSON line yields an error response rather than panicking.
        let bad = gw.handle_line("{not valid json");
        prop_assert!(bad.is_some());
        if let Some(v) = bad {
            prop_assert!(v.get("error").is_some());
        }

        // Valid JSON-RPC initialize request returns a negotiated protocolVersion in PROTOCOL_VERSIONS.
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL_VERSIONS[0],
                "capabilities": {},
                "clientInfo": { "name": "proptest", "version": "0.1.0" }
            }
        });
        let init_resp = gw.handle_line(&init_req.to_string());
        prop_assert!(init_resp.is_some());
        if let Some(resp) = init_resp {
            prop_assert_eq!(resp.get("id"), Some(&json!(req_id)));
            let ver = resp
                .get("result")
                .and_then(|r| r.get("protocolVersion"))
                .and_then(Value::as_str);
            prop_assert!(ver.is_some_and(|v| PROTOCOL_VERSIONS.contains(&v)));
        }

        // Tool list includes admin tools if and only if admin_tools == true.
        let list_val = gw.list();
        let names: BTreeSet<String> = list_val
            .get("tools")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.get("name").and_then(Value::as_str).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        prop_assert_eq!(names.contains(ATTACH_TOOL), admin_tools);
        prop_assert_eq!(names.contains(DETACH_TOOL), admin_tools);
        prop_assert_eq!(names.contains(STATUS_TOOL), admin_tools);
    }
}
