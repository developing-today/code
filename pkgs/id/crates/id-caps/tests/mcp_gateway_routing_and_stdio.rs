#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS, STATUS_TOOL, alias_for,
};
use serde_json::{Value, json};

struct StubResolver;

impl McpPublicationResolver for StubResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target == "calc" {
            McpResolution::Mcp {
                endpoint: "https://mcp.example/calc".to_owned(),
            }
        } else {
            McpResolution::NotMcp
        }
    }
}

struct StubClient;

impl McpEndpointClient for StubClient {
    fn list_tools(&self, _endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(vec![json!({
            "name": "add",
            "description": "Add two numbers",
            "inputSchema": {"type": "object"}
        })])
    }

    fn call_tool(
        &self,
        _endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Ok(json!({"tool": tool, "args": arguments}))
    }
}

#[test]
fn gateway_initializes_routes_upstream_tools_and_lists_admin_tools() {
    assert!(!PROTOCOL_VERSIONS.is_empty());
    let alias = alias_for("calc");
    assert!(!alias.is_empty());
    assert_eq!(alias, alias_for("calc"));

    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    reg.attach(["calc"], AttachOrigin::AdminRuntime, &StubResolver);

    let mut gw = McpGateway::new(
        reg,
        Box::new(StubResolver),
        Box::new(StubClient),
        true,
    );
    // McpGateway::new performs the initial tick itself; a further
    // tick with nothing newly staged reports no change.
    assert!(!gw.tick());

    let init = gw
        .handle_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {"protocolVersion": PROTOCOL_VERSIONS[0]}
            })
            .to_string(),
        )
        .unwrap();
    assert_eq!(init["id"], 1);
    assert!(init["result"].is_object());

    let list_val = gw.list();
    let tools = list_val["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == STATUS_TOOL));

    let routed_name = format!("{alias}__add");
    let route = gw.route(&routed_name).expect("upstream tool must be routed");
    let res = gw.call_route(&route, json!({"a": 2, "b": 3})).unwrap();
    assert_eq!(res["tool"], "add");
}
