//! Cross-module property-based tests for `mcp_bridge` x `mcp_gateway`
//! (`id-caps` audit run `2026-12-26T10:13:24Z`).
//!
//! Verifies [`id_caps::mcp_bridge::BridgeSession`] definition-hash pinning,
//! permanent termination on mutation, forbidden-tool refusal, and
//! [`id_caps::mcp_gateway`] alias normalization and deterministic route wiring.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, ToolDefinition,
    v1_tool_definitions,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpEndpointClient, McpGateway, McpUpstreamError, STATUS_TOOL,
    alias_for,
};
use proptest::prelude::*;
use serde_json::{Value, json};

struct StaticResolver;

impl McpPublicationResolver for StaticResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        McpResolution::Mcp {
            endpoint: format!("iroh://{target}"),
        }
    }
}

#[derive(Clone, Default)]
struct FakeClient {
    tools: Rc<RefCell<BTreeMap<String, Vec<String>>>>,
}

impl FakeClient {
    fn set_tools(&self, endpoint: &str, names: Vec<String>) {
        self.tools.borrow_mut().insert(endpoint.to_owned(), names);
    }
}

impl McpEndpointClient for FakeClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        self.tools
            .borrow()
            .get(endpoint)
            .map(|names| names.iter().map(|n| json!({ "name": n })).collect())
            .ok_or_else(|| "endpoint not found".to_owned())
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Ok(json!({
            "content": [{ "type": "text", "text": format!("{endpoint}:{tool}:{arguments}") }],
            "isError": false
        }))
    }
}

proptest! {
    #[test]
    fn bridge_session_pins_definitions_and_stays_terminated_after_drift(
        mutated_ceiling in "[a-z]{3,16}",
        idx_raw in 0usize..16usize,
    ) {
        let base_defs = v1_tool_definitions();
        prop_assert!(!base_defs.is_empty());

        let Ok(mut session) = BridgeSession::start(&base_defs) else {
            return Err(TestCaseError::fail("v1_tool_definitions must start cleanly"));
        };
        let pinned = session.pinned_definition_hash();
        prop_assert!(!session.is_terminated());
        prop_assert_eq!(session.verify_definitions(&base_defs), Ok(()));

        let idx = idx_raw % base_defs.len();
        let mut drifted: Vec<ToolDefinition> = base_defs.clone();
        drifted[idx].ceiling = format!("mutated-{mutated_ceiling}");

        let drift_res = session.verify_definitions(&drifted);
        prop_assert!(
            matches!(
                drift_res,
                Err(BridgeError::DefinitionChanged { expected, actual }) if expected == pinned && actual != pinned
            ),
            "expected DefinitionChanged"
        );
        prop_assert!(session.is_terminated());

        // Even presenting the original definitions again cannot un-terminate the session.
        prop_assert!(
            matches!(
                session.verify_definitions(&base_defs),
                Err(BridgeError::DefinitionChanged { .. })
            ),
            "expected DefinitionChanged"
        );
        prop_assert_eq!(
            session.tool_action("world.join", &json!({})),
            Err(BridgeError::Terminated)
        );
    }

    #[test]
    fn bridge_session_rejects_forbidden_and_unknown_tools_and_enforces_join_order(
        forb_idx in 0usize..FORBIDDEN_TOOL_NAMES.len(),
        unknown in "custom_[a-z]{3,10}",
    ) {
        let base_defs = v1_tool_definitions();
        let Ok(mut session) = BridgeSession::start(&base_defs) else {
            return Err(TestCaseError::fail("BridgeSession::start failed"));
        };

        let forbidden = FORBIDDEN_TOOL_NAMES[forb_idx];
        prop_assert_eq!(
            session.tool_action(forbidden, &json!({})),
            Err(BridgeError::UnknownTool {
                name: forbidden.to_owned(),
            })
        );
        prop_assert_eq!(
            session.tool_action(&unknown, &json!({})),
            Err(BridgeError::UnknownTool { name: unknown })
        );

        // Unjoined session refuses session-scoped tools.
        prop_assert_eq!(
            session.tool_action("screen.read", &json!({})),
            Err(BridgeError::NotJoined {
                tool: "screen.read",
            })
        );
        prop_assert_eq!(
            session.tool_action("world.leave", &json!({})),
            Err(BridgeError::NotJoined {
                tool: "world.leave",
            })
        );
        prop_assert!(!session.is_joined());
    }

    #[test]
    fn gateway_alias_for_always_normalizes_to_bounded_identifier(
        raw_target in ".{0,64}",
    ) {
        let alias = alias_for(&raw_target);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(alias
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        prop_assert!(!alias.trim_matches('_').is_empty());
    }

    #[test]
    fn gateway_tick_routes_attached_tools_and_preserves_admin_names(
        target_seg in "[a-z][a-z0-9]{1,8}",
        tool_name in "[a-z][a-z0-9_]{1,10}",
        admin_tools in any::<bool>(),
    ) {
        let target = format!("worlds/{target_seg}");
        let endpoint = format!("iroh://{target}");
        let client = FakeClient::default();
        client.set_tools(&endpoint, vec![tool_name.clone()]);

        let mut registry = McpAttachRegistry::new(
            RemovabilityPolicy::default().with(AttachOrigin::Config, true),
        );
        let attach_res = registry.attach([target.as_str()], AttachOrigin::AdminRuntime, &StaticResolver);
        prop_assert_eq!(attach_res.staged, vec![target.clone()]);

        let mut gw = McpGateway::new(
            registry,
            Box::new(StaticResolver),
            Box::new(client),
            admin_tools,
        );
        let merged_name = format!("{}_{}", alias_for(&target), tool_name);
        let Some(route) = gw.route(&merged_name) else {
            return Err(TestCaseError::fail("attached endpoint tool must have a route"));
        };
        prop_assert_eq!(route.target.as_str(), target.as_str());
        prop_assert_eq!(route.endpoint.as_str(), endpoint.as_str());
        prop_assert_eq!(route.original.as_str(), tool_name.as_str());

        // Built-in admin tools are present in list iff admin_tools is enabled.
        let list_val = gw.list();
        let names: Vec<&str> = list_val
            .get("tools")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.get("name").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        prop_assert!(names.contains(&merged_name.as_str()));
        prop_assert_eq!(names.contains(&ATTACH_TOOL), admin_tools);
        prop_assert_eq!(names.contains(&DETACH_TOOL), admin_tools);
        prop_assert_eq!(names.contains(&STATUS_TOOL), admin_tools);

        // Calling tool_action("world.join", ...) on BridgeSession with valid world returns SendFrame.
        let defs = v1_tool_definitions();
        let Ok(mut bridge) = BridgeSession::start(&defs) else {
            return Err(TestCaseError::fail("bridge start failed"));
        };
        let join = bridge.tool_action(
            "world.join",
            &json!({ "capability": "cap-1", "world": target_seg }),
        );
        prop_assert!(matches!(join, Ok(ToolAction::SendFrame(_))));
    }
}
