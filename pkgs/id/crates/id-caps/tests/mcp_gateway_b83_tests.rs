#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpRoute, McpUpstreamError, NAV_TOOL, PROTOCOL_VERSIONS, STATUS_TOOL,
    UPSTREAM_TICK_GAP, alias_for,
};

#[test]
fn alias_for_sanitizes_urls_and_falls_back_to_mcp() {
    assert_eq!(
        alias_for("https://example.test/tools/Search-V2/"),
        "search_v2"
    );
    assert_eq!(alias_for("local:notes"), "notes");
    assert_eq!(alias_for("///---///"), "mcp");
    assert_eq!(alias_for(""), "mcp");
}

#[test]
fn gateway_protocol_versions_and_tool_names_are_non_empty_and_unique() {
    assert!(!PROTOCOL_VERSIONS.is_empty());
    assert!(UPSTREAM_TICK_GAP.as_millis() > 0);

    let tools = [ATTACH_TOOL, DETACH_TOOL, STATUS_TOOL, NAV_TOOL];
    for (i, a) in tools.iter().enumerate() {
        assert!(!a.is_empty());
        for b in &tools[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

#[test]
fn mcp_route_and_upstream_error_equality() {
    let route = McpRoute {
        tick: 7,
        target: "https://example.test/mcp".to_owned(),
        endpoint: "https://example.test/mcp".to_owned(),
        original: "search".to_owned(),
    };
    assert_eq!(route.tick, 7);
    assert_eq!(route.original, "search");

    let e1 = McpUpstreamError::Transport("timeout".to_owned());
    let e2 = McpUpstreamError::Rpc(serde_json::json!({"code": -32601}));
    assert_ne!(e1, e2);
}
