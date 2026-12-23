#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Cursor;
use std::sync::mpsc;

use id_caps::mcp_attach::{
    McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, GatewayInput, McpEndpointClient, McpGateway, McpUpstreamError,
    NAV_TOOL, PROTOCOL_VERSIONS, STATUS_TOOL, alias_for, read_client_lines,
};
use serde_json::Value;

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

#[test]
fn gateway_constants_and_alias_for_are_deterministic() {
    assert!(!PROTOCOL_VERSIONS.is_empty());
    assert_eq!(ATTACH_TOOL, "id_mcp_attach");
    assert_eq!(DETACH_TOOL, "id_mcp_detach");
    assert_eq!(STATUS_TOOL, "id_mcp_status");
    assert_eq!(NAV_TOOL, "id_nav");

    let a1 = alias_for("org/world-alpha");
    let a2 = alias_for("org/world-alpha");
    assert_eq!(a1, a2);
    assert!(!a1.is_empty());
}

#[test]
fn read_client_lines_emits_lines_followed_by_eof() {
    let input = Cursor::new("{\"jsonrpc\":\"2.0\"}\n{\"id\":1}\n");
    let (tx, rx) = mpsc::channel();
    read_client_lines(input, &tx);

    let events: Vec<GatewayInput> = rx.try_iter().collect();
    assert_eq!(events.len(), 3);
    assert!(matches!(events[0], GatewayInput::Line(_)));
    assert!(matches!(events[1], GatewayInput::Line(_)));
    assert!(matches!(events[2], GatewayInput::Eof));
}

#[test]
fn gateway_new_initializes_baseline_snapshot_with_no_routes() {
    let reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let gw = McpGateway::new(
        reg,
        Box::new(EmptyResolver),
        Box::new(EmptyClient),
        true,
    );
    assert_eq!(gw.snapshot().tick, 1);
    assert!(gw.route("nonexistent_tool").is_none());
}
