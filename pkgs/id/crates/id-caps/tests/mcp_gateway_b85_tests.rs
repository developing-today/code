#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS,
    STATUS_TOOL, alias_for,
};
use serde_json::{Value, json};

struct DemoResolver;
impl McpPublicationResolver for DemoResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target == "demo.world" {
            McpResolution::Mcp {
                endpoint: "https://mcp.example/demo".to_owned(),
            }
        } else {
            McpResolution::NotMcp
        }
    }
}

struct DemoClient;
impl McpEndpointClient for DemoClient {
    fn list_tools(&self, _endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(vec![json!({
            "name": "ping",
            "description": "ping tool",
            "inputSchema": { "type": "object" }
        })])
    }

    fn call_tool(
        &self,
        _endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Ok(json!({ "tool": tool, "args": arguments }))
    }
}

#[test]
fn alias_for_produces_deterministic_prefixed_identifier() {
    let a = alias_for("demo.world");
    let b = alias_for("demo.world");
    assert_eq!(a, b);
    assert!(!a.is_empty());
    assert!(!PROTOCOL_VERSIONS.is_empty());
}

#[test]
fn gateway_ticks_attached_endpoint_and_routes_namespaced_tool() {
    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    reg.attach(["demo.world"], AttachOrigin::AdminRuntime, &DemoResolver);

    let mut gw = McpGateway::new(reg, Box::new(DemoResolver), Box::new(DemoClient), true);
    // McpGateway::new performs the initial tick itself; a further
    // tick with nothing newly staged reports no change.
    assert!(!gw.tick());
    let listed = gw.list();
    let tools = listed["tools"].as_array().expect("tools array");
    assert!(tools.iter().any(|t| t["name"] == ATTACH_TOOL));
    assert!(tools.iter().any(|t| t["name"] == DETACH_TOOL));
    assert!(tools.iter().any(|t| t["name"] == STATUS_TOOL));

    let routed_name = format!("{}_ping", alias_for("demo.world"));
    let route = gw.route(&routed_name).expect("namespaced tool must route");
    assert_eq!(route.original, "ping");
    let res = gw.call_route(&route, json!({"ok": true})).unwrap();
    assert_eq!(res["tool"], "ping");
}

#[test]
fn gateway_handles_initialize_jsonrpc_request() {
    let reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let mut gw = McpGateway::new(reg, Box::new(DemoResolver), Box::new(DemoClient), false);
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": PROTOCOL_VERSIONS[0] }
    });
    let resp = gw
        .handle_line(&req.to_string())
        .expect("initialize returns response");
    assert_eq!(resp["id"], 1);
    assert!(resp.get("result").is_some());
}
