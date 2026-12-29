//! Property-based tests for `id_caps::mcp_gateway` alias sanitization,
//! JSON-RPC protocol negotiation, error handling, notification gating,
//! and merged tool routing (Refs #20785, #4403).

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS,
    STATUS_TOOL, alias_for,
};
use proptest::prelude::*;
use serde_json::{Value, json};

struct StaticResolver {
    endpoint: String,
}

impl McpPublicationResolver for StaticResolver {
    fn resolve(&self, _target: &str) -> McpResolution {
        McpResolution::Mcp {
            endpoint: self.endpoint.clone(),
        }
    }
}

struct StaticClient {
    tools: Vec<Value>,
}

impl McpEndpointClient for StaticClient {
    fn list_tools(&self, _endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(self.tools.clone())
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Ok(json!({
            "content": [{ "type": "text", "text": format!("{endpoint}:{tool}:{arguments}") }]
        }))
    }
}

fn arb_seg() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9_-]{0,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn alias_for_sanitization_length_cap_and_fallback(
        raw in ".{0,64}",
        punct_only in "[/_: .!@#%-]{0,20}",
    ) {
        let alias = alias_for(&raw);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(alias.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        prop_assert!(!alias.trim_matches('_').is_empty());

        // Punctuation-only / empty targets always fall back to "mcp".
        prop_assert_eq!(alias_for(&punct_only), "mcp");
    }

    #[test]
    fn gateway_initialize_ping_and_error_envelopes(
        req_id in 1i64..10_000i64,
        ver_idx in 0usize..PROTOCOL_VERSIONS.len(),
        unknown_ver in "20[0-9]{2}-[0-9]{2}-[0-9]{2}",
        unknown_method in "custom/[a-z]{3,10}",
        admin_tools in any::<bool>(),
    ) {
        let mut gw = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(StaticResolver {
                endpoint: "ep://1".to_owned(),
            }),
            Box::new(StaticClient { tools: Vec::new() }),
            admin_tools,
        );

        // Supported protocol version is echoed verbatim.
        let supported = PROTOCOL_VERSIONS[ver_idx];
        let init_line = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "initialize",
            "params": { "protocolVersion": supported }
        })
        .to_string();
        let Some(resp) = gw.handle_line(&init_line) else {
            return Err(TestCaseError::fail("expected initialize response"));
        };
        prop_assert_eq!(resp["id"].as_i64(), Some(req_id));
        prop_assert_eq!(resp["result"]["protocolVersion"].as_str(), Some(supported));

        // Unknown protocol version falls back to PROTOCOL_VERSIONS[0].
        if !PROTOCOL_VERSIONS.contains(&unknown_ver.as_str()) {
            let fallback_line = json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "initialize",
                "params": { "protocolVersion": unknown_ver }
            })
            .to_string();
            let Some(fb) = gw.handle_line(&fallback_line) else {
                return Err(TestCaseError::fail("expected fallback response"));
            };
            prop_assert_eq!(
                fb["result"]["protocolVersion"].as_str(),
                Some(PROTOCOL_VERSIONS[0])
            );
        }

        // Ping returns empty object result.
        let ping_line = json!({ "jsonrpc": "2.0", "id": req_id, "method": "ping" }).to_string();
        let Some(ping_resp) = gw.handle_line(&ping_line) else {
            return Err(TestCaseError::fail("expected ping response"));
        };
        prop_assert_eq!(ping_resp["result"].clone(), json!({}));

        // Unknown method returns -32601.
        let bad_method = json!({ "jsonrpc": "2.0", "id": req_id, "method": unknown_method }).to_string();
        let Some(err_resp) = gw.handle_line(&bad_method) else {
            return Err(TestCaseError::fail("expected method-not-found error"));
        };
        prop_assert_eq!(err_resp["error"]["code"].as_i64(), Some(-32601));

        // Malformed JSON returns -32700; non-object JSON returns -32600.
        let Some(parse_err) = gw.handle_line("{not-json") else {
            return Err(TestCaseError::fail("expected parse error"));
        };
        prop_assert_eq!(parse_err["error"]["code"].as_i64(), Some(-32700));
        let Some(non_obj) = gw.handle_line("[1, 2, 3]") else {
            return Err(TestCaseError::fail("expected invalid request error"));
        };
        prop_assert_eq!(non_obj["error"]["code"].as_i64(), Some(-32600));

        // Admin tools appear in tools/list iff admin_tools is enabled.
        let list = gw.list();
        let Some(tools) = list["tools"].as_array() else {
            return Err(TestCaseError::fail("expected tools array"));
        };
        let has_admin = tools
            .iter()
            .any(|t| matches!(t["name"].as_str(), Some(ATTACH_TOOL | DETACH_TOOL | STATUS_TOOL)));
        prop_assert_eq!(has_admin, admin_tools);
    }

    #[test]
    fn gateway_tool_routing_and_initialized_notification_gate(
        target_seg in arb_seg(),
        tool_name in "[a-z][a-z0-9_]{1,12}",
    ) {
        let target = format!("ns/{target_seg}");
        let expected_alias = alias_for(&target);
        let expected_merged = format!("{expected_alias}_{tool_name}");

        let mut registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let resolver = StaticResolver {
            endpoint: "ep://demo".to_owned(),
        };
        let _ = registry.attach([target.as_str()], AttachOrigin::Flag, &resolver);

        let mut gw = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(StaticResolver {
                endpoint: "ep://demo".to_owned(),
            }),
            Box::new(StaticClient {
                tools: vec![json!({ "name": tool_name })],
            }),
            true,
        );
        // Baseline tick produces no notification.
        prop_assert!(gw.take_notification().is_none());

        // Stage attach on the live gateway registry and tick.
        let _ = gw
            .registry_mut()
            .attach([target.as_str()], AttachOrigin::Flag, &resolver);
        prop_assert!(gw.tick());

        // Notification is suppressed until client sends notifications/initialized.
        prop_assert!(gw.take_notification().is_none());
        let init_notif = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string();
        prop_assert!(gw.handle_line(&init_notif).is_none());

        // Exactly one list_changed notification is emitted, then cleared.
        let Some(notif) = gw.take_notification() else {
            return Err(TestCaseError::fail("expected list_changed notification"));
        };
        prop_assert_eq!(
            notif["method"].as_str(),
            Some("notifications/tools/list_changed")
        );
        prop_assert!(gw.take_notification().is_none());

        // Route points to the exact attached target, endpoint, and original tool name.
        let Some(route) = gw.route(&expected_merged) else {
            return Err(TestCaseError::fail("expected merged tool route"));
        };
        prop_assert_eq!(route.target, target);
        prop_assert_eq!(route.endpoint, "ep://demo");
        prop_assert_eq!(route.original, tool_name);
        let _ = registry;
    }
}
