//! Cross-module property-based tests for `mcp_bridge` and `mcp_gateway`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T11:35:45Z
//! - Run timestamp (America/Chicago): 2026-12-27T05:35:45-06:00
//! - Randomization seed: Gemini|2026-12-27T11:35:45Z|2026-12-27T05:35:45-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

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

struct TestResolver;

impl McpPublicationResolver for TestResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        McpResolution::Mcp {
            endpoint: format!("iroh://{target}"),
        }
    }
}

#[derive(Clone, Default)]
struct TestClient {
    tools: BTreeMap<String, Vec<String>>,
}

impl McpEndpointClient for TestClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        self.tools
            .get(endpoint)
            .map(|names| names.iter().map(|n| json!({ "name": n })).collect())
            .ok_or_else(|| "unreachable".to_owned())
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
    fn mcp_bridge_definition_pin_detects_tampering_and_terminates(
        extra_name in "[a-z][a-z0-9_.]{2,16}",
    ) {
        let base_defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&base_defs).unwrap();
        prop_assert!(!session.is_terminated());
        prop_assert!(session.verify_definitions(&base_defs).is_ok());

        let mut tampered = base_defs;
        tampered.push(ToolDefinition {
            name: extra_name,
            command: "shadow".to_owned(),
            ceiling: "shadow".to_owned(),
        });
        let err = session.verify_definitions(&tampered);
        prop_assert!(matches!(err, Err(BridgeError::DefinitionChanged { .. })), "expected Err(BridgeError::DefinitionChanged)");
        prop_assert!(session.is_terminated());

        let after = session.tool_action("world.join", &json!({ "capability": "cap-1" }));
        prop_assert_eq!(after, Err(BridgeError::Terminated));
    }

    #[test]
    fn mcp_bridge_forbidden_and_unknown_tools_refused(
        unknown_tool in "[a-z]{3,10}\\.[a-z]{3,10}",
    ) {
        let defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&defs).unwrap();
        for forbidden in FORBIDDEN_TOOL_NAMES {
            prop_assert_eq!(
                session.tool_action(forbidden, &json!({})),
                Err(BridgeError::UnknownTool {
                    name: forbidden.to_owned(),
                })
            );
        }
        let known: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
        if !known.contains(&unknown_tool.as_str()) {
            prop_assert_eq!(
                session.tool_action(&unknown_tool, &json!({})),
                Err(BridgeError::UnknownTool { name: unknown_tool })
            );
        }
    }

    #[test]
    fn mcp_bridge_join_screen_leave_lifecycle(
        cap_id in "[a-z0-9-]{3,16}",
        screen_line in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&defs).unwrap();
        prop_assert!(!session.is_joined());
        prop_assert_eq!(
            session.tool_action("screen.read", &json!({})),
            Err(BridgeError::NotJoined { tool: "screen.read" })
        );

        let join = session
            .tool_action("world.join", &json!({ "capability": cap_id }))
            .unwrap();
        prop_assert!(matches!(join, ToolAction::SendFrame(_)), "expected ToolAction::SendFrame");
        prop_assert!(session.is_joined());
        prop_assert_eq!(
            session.tool_action("world.join", &json!({ "capability": "dup" })),
            Err(BridgeError::AlreadyJoined)
        );

        session.observe_frame(&json!({
            "type": "screen",
            "revision": 1,
            "text": screen_line,
        }));
        let read_out = session.tool_action("screen.read", &json!({})).unwrap();
        prop_assert!(matches!(read_out, ToolAction::Local(_)), "expected ToolAction::Local");

        let leave = session.tool_action("world.leave", &json!({})).unwrap();
        prop_assert_eq!(leave, ToolAction::Close);
        prop_assert!(!session.is_joined());
    }

    #[test]
    fn mcp_gateway_alias_for_sanitized_nonempty_and_bounded(raw in ".{0,64}") {
        let alias = alias_for(&raw);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(alias
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
    }

    #[test]
    fn cross_module_gateway_routes_and_bridge_pinned_surface(
        target_seg in "[a-z][a-z0-9]{2,10}",
    ) {
        let target = format!("worlds/{target_seg}");
        let endpoint = format!("iroh://{target}");
        let bridge_tools: Vec<String> = v1_tool_definitions()
            .into_iter()
            .map(|d| d.name)
            .collect();

        let mut client = TestClient::default();
        client.tools.insert(endpoint, bridge_tools.clone());

        let mut registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let _ = registry.attach([target.as_str()], AttachOrigin::AdminRuntime, &TestResolver);

        let gw = McpGateway::new(
            registry,
            Box::new(TestResolver),
            Box::new(client),
            true,
        );
        let listed = gw.list();
        let tools_arr = listed["tools"].as_array().unwrap();
        let listed_names: Vec<&str> = tools_arr
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();

        prop_assert!(listed_names.contains(&ATTACH_TOOL));
        prop_assert!(listed_names.contains(&DETACH_TOOL));
        prop_assert!(listed_names.contains(&STATUS_TOOL));

        let alias = alias_for(&target);
        for tool in &bridge_tools {
            // Gateway tool names join alias and tool with a single underscore (mcp_gateway.rs).
            let routed_name = format!("{alias}_{tool}");
            let route = gw.route(&routed_name);
            prop_assert!(route.is_some());
            prop_assert_eq!(route.unwrap().original, tool.as_str());
        }
    }
}
