#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based integration tests for `mcp_attach`, `mcp_bridge`,
//! and `mcp_gateway` (run `20261223-031102z`).

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, v1_tool_definitions,
};
use id_caps::mcp_gateway::{
    McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS, alias_for,
};
use proptest::prelude::*;
use serde_json::{Value, json};

struct StaticResolver {
    endpoint_prefix: String,
}

impl McpPublicationResolver for StaticResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target.starts_with("notmcp:") {
            McpResolution::NotMcp
        } else if target.starts_with("missing:") {
            McpResolution::Unresolved {
                reason: "not found".to_owned(),
            }
        } else {
            McpResolution::Mcp {
                endpoint: format!("{}{target}", self.endpoint_prefix),
            }
        }
    }
}

struct EchoClient;

impl McpEndpointClient for EchoClient {
    fn list_tools(&self, _endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(vec![json!({
            "name": "ping",
            "description": "health check",
            "inputSchema": { "type": "object" }
        })])
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Ok(json!({
            "endpoint": endpoint,
            "tool": tool,
            "arguments": arguments,
        }))
    }
}

fn origin_strategy() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `McpAttachRegistry` stages attachments until `begin_tick()`, preserves
    /// prior `McpTickSnapshot` immutability, and enforces `RemovabilityPolicy`
    /// on `detach()`.
    #[test]
    fn mcp_attach_registry_tick_isolation_and_removability_policy(
        target_slug in "[a-z][a-z0-9_-]{2,14}",
        origin in origin_strategy(),
        allow_remove in any::<bool>(),
    ) {
        let policy = RemovabilityPolicy::default().with(origin, allow_remove);
        prop_assert_eq!(policy.removable(origin), allow_remove);

        let resolver = StaticResolver {
            endpoint_prefix: "http://127.0.0.1:9000/".to_owned(),
        };
        let mut reg = McpAttachRegistry::new(policy);

        // Detaching an unattached target returns NotAttached.
        prop_assert_eq!(reg.detach(&target_slug), Err(McpDetachRefusal::NotAttached));

        let report = reg.attach([target_slug.as_str(), "   ", "notmcp:x", "missing:y"], origin, &resolver);
        prop_assert_eq!(&report.staged, &vec![target_slug.clone()]);
        prop_assert_eq!(report.invalid.len(), 1);
        prop_assert_eq!(report.not_mcp.len(), 1);
        prop_assert_eq!(report.unresolved.len(), 1);
        prop_assert!(reg.has_staged());

        let snap1 = reg.begin_tick();
        prop_assert!(!reg.has_staged());
        let att = snap1.get(&target_slug).unwrap();
        prop_assert_eq!(att.origin, origin);

        let detach_res = reg.detach(&target_slug);
        if allow_remove {
            prop_assert_eq!(detach_res, Ok(()));
            // Prior snapshot remains unaffected until the next tick.
            prop_assert!(snap1.get(&target_slug).is_some());
            let snap2 = reg.begin_tick();
            prop_assert!(snap2.get(&target_slug).is_none());
        } else {
            prop_assert_eq!(detach_res, Err(McpDetachRefusal::NotRemovable { origin }));
        }
    }

    /// `BridgeSession` pins v1 tool definitions, excludes all
    /// `FORBIDDEN_TOOL_NAMES`, terminates permanently on any definition drift,
    /// and rejects unknown tools before termination.
    #[test]
    fn mcp_bridge_definition_pinning_and_termination_invariants(
        mut_idx in 0usize..v1_tool_definitions().len(),
        extra_suffix in "[a-z]{2,8}",
    ) {
        let defs = v1_tool_definitions();
        prop_assert!(!defs.is_empty());
        for def in &defs {
            prop_assert!(!FORBIDDEN_TOOL_NAMES.contains(&def.name.as_str()));
        }

        let mut session = BridgeSession::start(&defs).unwrap();
        prop_assert!(!session.is_terminated());
        prop_assert!(session.verify_definitions(&defs).is_ok());

        // Unknown tool is refused with UnknownTool before termination.
        let unknown_name = format!("unknown.{extra_suffix}");
        prop_assert!(matches!(
            session.tool_action(&unknown_name, &json!({})),
            Err(BridgeError::UnknownTool { .. })
        ), "expected Err");

        // Mutating any definition triggers DefinitionChanged and terminates the session.
        let mut drifted = defs;
        drifted[mut_idx].ceiling.push_str(&extra_suffix);
        let drift_res = session.verify_definitions(&drifted);
        prop_assert!(matches!(drift_res, Err(BridgeError::DefinitionChanged { .. })), "expected Err");
        prop_assert!(session.is_terminated());

        // Subsequent tool_action calls fail closed with Terminated.
        prop_assert!(matches!(
            session.tool_action("world.leave", &json!({})),
            Err(BridgeError::Terminated)
        ), "expected Err");
    }

    /// `mcp_gateway::alias_for` is deterministic and non-empty, and `McpGateway`
    /// exposes routes after `tick()` for attached targets.
    #[test]
    fn mcp_gateway_alias_and_tick_routing_invariants(
        target_slug in "[a-z][a-z0-9-]{2,12}",
    ) {
        prop_assert!(!PROTOCOL_VERSIONS.is_empty());

        let alias1 = alias_for(&target_slug);
        let alias2 = alias_for(&target_slug);
        prop_assert_eq!(&alias1, &alias2);
        prop_assert!(!alias1.is_empty());

        let resolver = StaticResolver {
            endpoint_prefix: "http://127.0.0.1:9100/".to_owned(),
        };
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        reg.attach([target_slug.as_str()], AttachOrigin::AdminRuntime, &resolver);

        let mut gw = McpGateway::new(
            reg,
            Box::new(StaticResolver {
                endpoint_prefix: "http://127.0.0.1:9100/".to_owned(),
            }),
            Box::new(EchoClient),
            false,
        );
        // McpGateway::new performs the initial tick itself; a further
        // tick with nothing newly staged reports no change.
        let changed = gw.tick();
        prop_assert!(!changed);
        prop_assert!(gw.snapshot().get(&target_slug).is_some());

        let list = gw.list();
        prop_assert!(list.is_object() || list.is_array());
    }
}
