#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_attach::{
    McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS, alias_for,
};
use serde_json::{Value, json};

struct EmptyResolver;
impl McpPublicationResolver for EmptyResolver {
    fn resolve(&self, _target: &str) -> McpResolution {
        McpResolution::NotMcp
    }
}

struct EmptyClient;
impl McpEndpointClient for EmptyClient {
    fn list_tools(&self, _endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(Vec::new())
    }
    fn call_tool(
        &self,
        _endpoint: &str,
        _tool: &str,
        _arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Err(McpUpstreamError::Transport("unused".to_owned()))
    }
}

fn gateway(admin_tools: bool) -> McpGateway {
    McpGateway::new(
        McpAttachRegistry::new(RemovabilityPolicy::default()),
        Box::new(EmptyResolver),
        Box::new(EmptyClient),
        admin_tools,
    )
}

#[test]
fn alias_for_produces_deterministic_non_empty_prefix() {
    let a1 = alias_for("org/tools/search");
    let a2 = alias_for("org/tools/search");
    assert_eq!(a1, a2);
    assert!(!a1.is_empty());
}

#[test]
fn handle_line_rejects_invalid_json_and_non_object_payloads() {
    let mut gw = gateway(false);
    let parse_err = gw.handle_line("{not-json").unwrap();
    assert_eq!(parse_err["error"]["code"], json!(-32700));

    let invalid_req = gw.handle_line("[1, 2, 3]").unwrap();
    assert_eq!(invalid_req["error"]["code"], json!(-32600));
}

#[test]
fn initialize_negotiates_supported_protocol_version() {
    let mut gw = gateway(true);
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": PROTOCOL_VERSIONS[0] }
    });
    let resp = gw.handle_line(&req.to_string()).unwrap();
    assert_eq!(resp["id"], json!(1));
    assert_eq!(
        resp["result"]["protocolVersion"],
        json!(PROTOCOL_VERSIONS[0])
    );
}
