//! Contract tests for `id_caps::mcp_gateway` (`McpGateway`, `McpRoute`,
//! `McpEndpointClient`, `McpUpstreamError`, `GatewayInput`, `alias_for`,
//! `read_client_lines`, and protocol constants) verifying the JSON-RPC MCP
//! gateway surface against `WANTS_PROTOCOL.md`.
//!
//! Refs #20792, #20785, #28216.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::mpsc;
use std::time::Duration;

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, GatewayInput, McpEndpointClient, McpGateway, McpUpstreamError,
    NAV_TOOL, PROTOCOL_VERSIONS, STATUS_TOOL, UPSTREAM_TICK_GAP, alias_for, read_client_lines,
};
use proptest::prelude::*;
use serde_json::{Value, json};

struct MapResolver {
    entries: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for MapResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.entries
            .get(target)
            .cloned()
            .unwrap_or(McpResolution::NotMcp)
    }
}

struct StubClient {
    tools: BTreeMap<String, Vec<Value>>,
    responses: BTreeMap<(String, String), Result<Value, McpUpstreamError>>,
}

impl McpEndpointClient for StubClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        self.tools
            .get(endpoint)
            .cloned()
            .ok_or_else(|| format!("missing endpoint {endpoint}"))
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        _arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        self.responses
            .get(&(endpoint.to_owned(), tool.to_owned()))
            .cloned()
            .unwrap_or_else(|| Err(McpUpstreamError::Transport("not stubbed".to_owned())))
    }
}

fn empty_gateway(admin_tools: bool) -> McpGateway {
    McpGateway::new(
        McpAttachRegistry::new(RemovabilityPolicy::default()),
        Box::new(MapResolver {
            entries: BTreeMap::new(),
        }),
        Box::new(StubClient {
            tools: BTreeMap::new(),
            responses: BTreeMap::new(),
        }),
        admin_tools,
    )
}

#[test]
fn constants_and_protocol_versions_contract() {
    assert_eq!(
        PROTOCOL_VERSIONS,
        &["2025-06-18", "2025-03-26", "2024-11-05"]
    );
    assert_eq!(ATTACH_TOOL, "id_mcp_attach");
    assert_eq!(DETACH_TOOL, "id_mcp_detach");
    assert_eq!(STATUS_TOOL, "id_mcp_status");
    assert_eq!(NAV_TOOL, "id_nav");
    assert_eq!(UPSTREAM_TICK_GAP, Duration::from_millis(500));
}

#[test]
fn alias_for_normalizes_segments_truncates_and_falls_back_to_mcp() {
    assert_eq!(alias_for("id://org/My-World/"), "my_world");
    assert_eq!(alias_for("ns:Alpha.Beta"), "alpha_beta");
    assert_eq!(alias_for(""), "mcp");
    assert_eq!(alias_for("///---___///"), "mcp");

    let long_alias = alias_for("org/abcdefghijklmnopqrstuvwxyz0123456789");
    assert_eq!(long_alias.len(), 24);
    assert_eq!(long_alias, "abcdefghijklmnopqrstuvwx");
}

#[test]
fn handle_line_jsonrpc_errors_and_initialize_version_negotiation() {
    let mut gw = empty_gateway(false);

    // Invalid JSON -> -32700 parse error.
    let parse_err = gw.handle_line("{not valid json");
    assert!(parse_err.is_some());
    if let Some(resp) = parse_err {
        assert_eq!(resp["error"]["code"], json!(-32700));
    }

    // Non-object JSON -> -32600 invalid request.
    let non_obj = gw.handle_line("[1, 2, 3]");
    assert!(non_obj.is_some());
    if let Some(resp) = non_obj {
        assert_eq!(resp["error"]["code"], json!(-32600));
    }

    // Missing method with id -> -32600 invalid request.
    let missing_method = gw.handle_line(r#"{"jsonrpc":"2.0","id":7}"#);
    assert!(missing_method.is_some());
    if let Some(resp) = missing_method {
        assert_eq!(resp["id"], json!(7));
        assert_eq!(resp["error"]["code"], json!(-32600));
    }

    // Unknown method -> -32601 method not found.
    let unknown_method = gw.handle_line(r#"{"jsonrpc":"2.0","id":8,"method":"no/such"}"#);
    assert!(unknown_method.is_some());
    if let Some(resp) = unknown_method {
        assert_eq!(resp["error"]["code"], json!(-32601));
    }

    // Ping succeeds with empty object.
    let ping = gw.handle_line(r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#);
    assert_eq!(ping, Some(json!({"jsonrpc": "2.0", "id": 9, "result": {}})));

    // Initialize negotiates supported version or defaults to newest.
    let init_known = gw.handle_line(
        r#"{"jsonrpc":"2.0","id":10,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
    );
    assert!(init_known.is_some());
    if let Some(resp) = init_known {
        assert_eq!(resp["result"]["protocolVersion"], json!("2024-11-05"));
        assert_eq!(
            resp["result"]["capabilities"]["tools"]["listChanged"],
            json!(true)
        );
    }

    let init_unknown = gw.handle_line(
        r#"{"jsonrpc":"2.0","id":11,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
    );
    assert!(init_unknown.is_some());
    if let Some(resp) = init_unknown {
        assert_eq!(
            resp["result"]["protocolVersion"],
            json!(PROTOCOL_VERSIONS[0])
        );
    }

    // Notification returns None.
    assert_eq!(
        gw.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
        None
    );
}

#[test]
fn admin_attach_detach_tick_and_list_changed_notification_contract() {
    let mut resolver_map = BTreeMap::new();
    resolver_map.insert(
        "world/alpha".to_owned(),
        McpResolution::Mcp {
            endpoint: "ep://alpha".to_owned(),
        },
    );
    let mut tools_map = BTreeMap::new();
    tools_map.insert(
        "ep://alpha".to_owned(),
        vec![json!({ "name": "echo", "description": "Echo input" })],
    );
    let mut responses = BTreeMap::new();
    responses.insert(
        ("ep://alpha".to_owned(), "echo".to_owned()),
        Ok(json!({ "content": [{ "type": "text", "text": "pong" }], "isError": false })),
    );

    let mut gw = McpGateway::new(
        McpAttachRegistry::new(RemovabilityPolicy::default()),
        Box::new(MapResolver {
            entries: resolver_map,
        }),
        Box::new(StubClient {
            tools: tools_map,
            responses,
        }),
        true,
    );

    // Stage attach via admin tool; not visible until tick.
    let attach_resp = gw.handle_line(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"id_mcp_attach","arguments":{"targets":["world/alpha"]}}}"#,
    );
    assert!(attach_resp.is_some());
    assert!(gw.route("alpha_echo").is_none());

    // Tick applies attachment; notification stays queued until client_ready.
    assert!(gw.tick());
    assert!(gw.take_notification().is_none());

    let route = gw.route("alpha_echo");
    assert!(route.is_some());
    if let Some(r) = route {
        assert_eq!(r.target, "world/alpha");
        assert_eq!(r.endpoint, "ep://alpha");
        assert_eq!(r.original, "echo");
        assert!(gw.call_route(&r, json!({})).is_ok());
    }

    // After notifications/initialized, exactly one list_changed notification is emitted.
    assert_eq!(
        gw.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
        None
    );
    assert_eq!(
        gw.take_notification(),
        Some(json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" }))
    );
    assert_eq!(gw.take_notification(), None);

    // Stage detach via admin tool and tick to remove.
    let detach_resp = gw.handle_line(
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"id_mcp_detach","arguments":{"target":"world/alpha"}}}"#,
    );
    assert!(detach_resp.is_some());
    assert!(gw.tick());
    assert!(gw.route("alpha_echo").is_none());
    assert_eq!(
        gw.take_notification(),
        Some(json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" }))
    );
}

#[test]
fn reserved_tool_collision_and_upstream_error_forwarding_contract() {
    let mut resolver_map = BTreeMap::new();
    resolver_map.insert(
        "id".to_owned(),
        McpResolution::Mcp {
            endpoint: "ep://id".to_owned(),
        },
    );
    let mut tools_map = BTreeMap::new();
    tools_map.insert(
        "ep://id".to_owned(),
        vec![
            // Collides with reserved STATUS_TOOL ("id_mcp_status") when admin_tools == true.
            json!({ "name": "mcp_status" }),
            json!({ "name": "rpc_fail" }),
            json!({ "name": "net_fail" }),
        ],
    );
    let mut responses = BTreeMap::new();
    responses.insert(
        ("ep://id".to_owned(), "rpc_fail".to_owned()),
        Err(McpUpstreamError::Rpc(
            json!({ "code": -32001, "message": "upstream boom" }),
        )),
    );
    responses.insert(
        ("ep://id".to_owned(), "net_fail".to_owned()),
        Err(McpUpstreamError::Transport("connection reset".to_owned())),
    );

    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let resolver = MapResolver {
        entries: resolver_map,
    };
    let _ = reg.attach(&["id".to_owned()], AttachOrigin::Config, &resolver);

    let mut gw = McpGateway::new(
        reg,
        Box::new(resolver),
        Box::new(StubClient {
            tools: tools_map,
            responses,
        }),
        true,
    );

    // Reserved name collision must be skipped from routes.
    assert!(gw.route(STATUS_TOOL).is_none());
    assert!(gw.route("id_rpc_fail").is_some());
    assert!(gw.route("id_net_fail").is_some());

    // Upstream JSON-RPC error passes through verbatim.
    let rpc_err = gw.handle_line(
        r#"{"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"id_rpc_fail"}}"#,
    );
    assert_eq!(
        rpc_err,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 20,
            "error": { "code": -32001, "message": "upstream boom" }
        }))
    );

    // Upstream transport error surfaces as isError: true tool result.
    let net_err = gw.handle_line(
        r#"{"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"id_net_fail"}}"#,
    );
    assert!(net_err.is_some());
    if let Some(resp) = net_err {
        assert_eq!(resp["result"]["isError"], json!(true));
    }
}

#[test]
fn serve_stdio_and_read_client_lines_contract() {
    let mut gw = empty_gateway(false);
    let input = Cursor::new(
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
    );
    let mut out = Vec::new();
    let served = gw.serve_stdio(input, &mut out);
    assert!(served.is_ok());

    let text = String::from_utf8(out);
    assert!(text.is_ok());
    if let Ok(lines_str) = text {
        let lines: Vec<&str> = lines_str.lines().collect();
        assert_eq!(lines.len(), 1);
        let parsed: Result<Value, _> = serde_json::from_str(lines[0]);
        assert_eq!(
            parsed.ok(),
            Some(json!({"jsonrpc": "2.0", "id": 1, "result": {}}))
        );
    }

    let (tx, rx) = mpsc::channel();
    read_client_lines(Cursor::new(b"{\"a\":1}\n"), &tx);
    assert!(matches!(rx.try_recv(), Ok(GatewayInput::Line(_))));
    assert!(matches!(rx.try_recv(), Ok(GatewayInput::Eof)));
}

proptest! {
    #[test]
    fn prop_alias_for_is_nonempty_lowercase_ascii_and_bounded(target in ".*") {
        let alias = alias_for(&target);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(alias.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        prop_assert!(!alias.trim_matches('_').is_empty());
    }

    #[test]
    fn prop_initialize_always_selects_supported_protocol_version(
        requested in "[0-9a-zA-Z-]{0,16}",
    ) {
        let mut gw = empty_gateway(false);
        let req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": requested },
        });
        let line = serde_json::to_string(&req);
        prop_assert!(line.is_ok());
        if let Ok(line_str) = line {
            let resp = gw.handle_line(&line_str);
            prop_assert!(resp.is_some());
            if let Some(val) = resp {
                let negotiated = val["result"]["protocolVersion"].as_str();
                prop_assert!(negotiated.is_some());
                if let Some(ver) = negotiated {
                    prop_assert!(PROTOCOL_VERSIONS.contains(&ver));
                    if PROTOCOL_VERSIONS.contains(&requested.as_str()) {
                        prop_assert_eq!(ver, requested.as_str());
                    } else {
                        prop_assert_eq!(ver, PROTOCOL_VERSIONS[0]);
                    }
                }
            }
        }
    }
}
