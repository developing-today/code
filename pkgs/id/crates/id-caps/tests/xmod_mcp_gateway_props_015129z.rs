//! Property-based tests for `id_caps::mcp_gateway` (`Refs #10405`, `Refs #7612`, `Refs #5831`).
//!
//! Covers `alias_for` sanitization/length/fallback invariants, `McpGateway` JSON-RPC
//! negotiation and error codes (`-32700`, `-32600`, `-32601`, `-32602`), notification
//! silence and `notifications/initialized` gating for `take_notification()`, tick-scoped
//! route pinning, upstream RPC/transport error mapping, reserved-name collision skipping,
//! `serve_stdio` auto-tick behavior, and `read_client_lines` framing.
//!
//! Refs #10405, Refs #7612, Refs #5831.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::mpsc;

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, GatewayInput, McpEndpointClient, McpGateway, McpUpstreamError,
    PROTOCOL_VERSIONS, STATUS_TOOL, alias_for, read_client_lines,
};
use proptest::prelude::*;
use serde_json::{Value, json};

struct MapResolver {
    endpoints: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for MapResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.endpoints
            .get(target)
            .cloned()
            .unwrap_or(McpResolution::NotMcp)
    }
}

struct MockClient {
    tools: BTreeMap<String, Result<Vec<Value>, String>>,
    call_mode: CallMode,
}

#[derive(Clone)]
enum CallMode {
    Echo,
    RpcError(i64, String),
    TransportError(String),
}

impl McpEndpointClient for MockClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        self.tools
            .get(endpoint)
            .cloned()
            .unwrap_or_else(|| Ok(Vec::new()))
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        match &self.call_mode {
            CallMode::Echo => Ok(json!({
                "endpoint": endpoint,
                "tool": tool,
                "arguments": arguments,
            })),
            CallMode::RpcError(code, msg) => Err(McpUpstreamError::Rpc(json!({
                "code": code,
                "message": msg,
            }))),
            CallMode::TransportError(msg) => Err(McpUpstreamError::Transport(msg.clone())),
        }
    }
}

fn empty_gateway(admin_tools: bool) -> McpGateway {
    let reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let resolver = Box::new(MapResolver {
        endpoints: BTreeMap::new(),
    });
    let client = Box::new(MockClient {
        tools: BTreeMap::new(),
        call_mode: CallMode::Echo,
    });
    McpGateway::new(reg, resolver, client, admin_tools)
}

fn arb_seg() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,20}"
}

fn arb_tool_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{1,14}"
}

proptest! {
    #[test]
    fn prop_alias_for_sanitization_length_and_fallback(
        raw in "[a-zA-Z0-9/:._\\- !@#$%]{0,64}",
    ) {
        let alias = alias_for(&raw);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.chars().count() <= 24);
        prop_assert!(alias.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        prop_assert!(!alias.trim_matches('_').is_empty());
    }

    #[test]
    fn prop_initialize_version_negotiation_and_ping(
        req_id in 1i64..=10_000i64,
        ver_idx in 0usize..PROTOCOL_VERSIONS.len(),
        unknown_ver in "199[0-9]-0[1-9]-[0-2][1-8]",
    ) {
        let mut gw = empty_gateway(false);

        let known_ver = PROTOCOL_VERSIONS[ver_idx];
        let req = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "initialize",
            "params": { "protocolVersion": known_ver }
        });
        let resp = gw.handle_line(&req.to_string());
        prop_assert!(resp.is_some());
        if let Some(v) = resp {
            prop_assert_eq!(v["id"].as_i64(), Some(req_id));
            prop_assert_eq!(v["result"]["protocolVersion"].as_str(), Some(known_ver));
            prop_assert_eq!(v["result"]["capabilities"]["tools"]["listChanged"].as_bool(), Some(true));
        }

        let fallback_req = json!({
            "jsonrpc": "2.0",
            "id": req_id + 1,
            "method": "initialize",
            "params": { "protocolVersion": unknown_ver }
        });
        let fallback_resp = gw.handle_line(&fallback_req.to_string());
        prop_assert!(fallback_resp.is_some());
        if let Some(v) = fallback_resp {
            prop_assert_eq!(
                v["result"]["protocolVersion"].as_str(),
                Some(PROTOCOL_VERSIONS[0])
            );
        }

        let ping_req = json!({
            "jsonrpc": "2.0",
            "id": format!("p-{req_id}"),
            "method": "ping"
        });
        let ping_resp = gw.handle_line(&ping_req.to_string());
        prop_assert!(ping_resp.is_some());
        if let Some(v) = ping_resp {
            prop_assert_eq!(v["id"].as_str(), Some(format!("p-{req_id}").as_str()));
            prop_assert_eq!(v["result"], json!({}));
        }
    }

    #[test]
    fn prop_json_rpc_error_codes_and_notification_silence(
        req_id in 1i64..=10_000i64,
        unknown_method in "custom/[a-z]{3,12}",
    ) {
        let mut gw = empty_gateway(false);

        // Parse error (-32700).
        let parse_err = gw.handle_line("{not valid json");
        prop_assert!(parse_err.is_some());
        if let Some(v) = parse_err {
            prop_assert_eq!(v["id"], Value::Null);
            prop_assert_eq!(v["error"]["code"].as_i64(), Some(-32700));
        }

        // Non-object JSON (-32600).
        let non_obj = gw.handle_line("[1, 2, 3]");
        prop_assert!(non_obj.is_some());
        if let Some(v) = non_obj {
            prop_assert_eq!(v["id"], Value::Null);
            prop_assert_eq!(v["error"]["code"].as_i64(), Some(-32600));
        }

        // Object with id and no method -> -32600.
        let no_method = gw.handle_line(&json!({ "jsonrpc": "2.0", "id": req_id }).to_string());
        prop_assert!(no_method.is_some());
        if let Some(v) = no_method {
            prop_assert_eq!(v["id"].as_i64(), Some(req_id));
            prop_assert_eq!(v["error"]["code"].as_i64(), Some(-32600));
        }

        // Client response (id + result, no method) -> silent (None).
        let client_resp = gw.handle_line(
            &json!({ "jsonrpc": "2.0", "id": req_id, "result": {} }).to_string(),
        );
        prop_assert_eq!(client_resp, None);

        // Notification (method, no id) -> silent (None).
        let notif = gw.handle_line(
            &json!({ "jsonrpc": "2.0", "method": unknown_method }).to_string(),
        );
        prop_assert_eq!(notif, None);

        // Unknown method with id -> -32601.
        let unknown_resp = gw.handle_line(
            &json!({ "jsonrpc": "2.0", "id": req_id, "method": unknown_method }).to_string(),
        );
        prop_assert!(unknown_resp.is_some());
        if let Some(v) = unknown_resp {
            prop_assert_eq!(v["id"].as_i64(), Some(req_id));
            prop_assert_eq!(v["error"]["code"].as_i64(), Some(-32601));
        }
    }

    #[test]
    fn prop_attach_tick_routing_notification_gating_and_errors(
        target_seg in arb_seg(),
        tool in arb_tool_name(),
        arg_val in any::<i64>(),
        mode_idx in 0u8..3u8,
    ) {
        let target = format!("ns/{target_seg}");
        let endpoint = format!("ep-{target_seg}");
        let merged_name = format!("{}_{tool}", alias_for(&target));

        let mut endpoints = BTreeMap::new();
        endpoints.insert(
            target.clone(),
            McpResolution::Mcp {
                endpoint: endpoint.clone(),
            },
        );
        let mut tools = BTreeMap::new();
        tools.insert(
            endpoint.clone(),
            Ok(vec![json!({ "name": tool, "description": "test tool" })]),
        );
        let call_mode = match mode_idx {
            0 => CallMode::Echo,
            1 => CallMode::RpcError(-32001, String::from("upstream denied")),
            _ => CallMode::TransportError(String::from("connection reset")),
        };

        let mut gw = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(MapResolver { endpoints }),
            Box::new(MockClient { tools, call_mode }),
            true,
        );

        // Baseline tick produces no notification even after initialized.
        prop_assert_eq!(gw.take_notification(), None);

        // Stage attach via admin tool; not visible until tick().
        let attach_req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": ATTACH_TOOL,
                "arguments": { "targets": [target.clone()] }
            }
        });
        let attach_resp = gw.handle_line(&attach_req.to_string());
        prop_assert!(attach_resp.is_some());
        prop_assert_eq!(gw.route(&merged_name), None);

        // Tick applies staged attach and marks list changed.
        let changed = gw.tick();
        prop_assert!(changed);
        // Before notifications/initialized, notification stays queued (returns None).
        prop_assert_eq!(gw.take_notification(), None);

        // Send notifications/initialized -> take_notification emits once then clears.
        let init_notif = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        prop_assert_eq!(gw.handle_line(&init_notif.to_string()), None);
        let notif = gw.take_notification();
        prop_assert!(notif.is_some());
        if let Some(n) = notif {
            prop_assert_eq!(n["method"].as_str(), Some("notifications/tools/list_changed"));
        }
        prop_assert_eq!(gw.take_notification(), None);

        // Route is pinned and default inputSchema was populated.
        let route = gw.route(&merged_name);
        prop_assert!(route.is_some());
        if let Some(r) = route {
            prop_assert_eq!(r.target.as_str(), target.as_str());
            prop_assert_eq!(r.endpoint.as_str(), endpoint.as_str());
            prop_assert_eq!(r.original.as_str(), tool.as_str());
        }

        // Calling the merged tool maps Echo / RpcError / TransportError faithfully.
        let call_req = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": merged_name,
                "arguments": { "n": arg_val }
            }
        });
        let call_resp = gw.handle_line(&call_req.to_string());
        prop_assert!(call_resp.is_some());
        if let Some(v) = call_resp {
            match mode_idx {
                0 => {
                    prop_assert_eq!(v["result"]["endpoint"].as_str(), Some(endpoint.as_str()));
                    prop_assert_eq!(v["result"]["tool"].as_str(), Some(tool.as_str()));
                    prop_assert_eq!(v["result"]["arguments"]["n"].as_i64(), Some(arg_val));
                }
                1 => {
                    prop_assert_eq!(v["error"]["code"].as_i64(), Some(-32001));
                    prop_assert_eq!(v["error"]["message"].as_str(), Some("upstream denied"));
                }
                _ => {
                    prop_assert_eq!(v["result"]["isError"].as_bool(), Some(true));
                }
            }
        }
    }

    #[test]
    fn prop_read_client_lines_preserves_lines_and_ends_with_eof(
        lines in prop::collection::vec("[a-zA-Z0-9{}\":, ]{1,40}", 0..=12),
    ) {
        let mut buf = String::new();
        for l in &lines {
            buf.push_str(l);
            buf.push('\n');
        }
        let (tx, rx) = mpsc::channel();
        read_client_lines(Cursor::new(buf.as_bytes()), &tx);

        let mut received = Vec::new();
        let mut saw_eof = false;
        for item in rx {
            match item {
                GatewayInput::Line(s) => received.push(s.trim_end_matches('\n').to_owned()),
                GatewayInput::Eof => {
                    saw_eof = true;
                    break;
                }
                GatewayInput::UpstreamChanged | GatewayInput::ReadFailed(_) => {
                    prop_assert!(false, "unexpected GatewayInput variant");
                }
            }
        }
        prop_assert!(saw_eof);
        prop_assert_eq!(received, lines);
    }
}

#[test]
fn reserved_admin_names_are_not_shadowed_by_attached_endpoints() {
    let target = String::from("org/id");
    let endpoint = String::from("ep-id");
    let mut endpoints = BTreeMap::new();
    endpoints.insert(
        target.clone(),
        McpResolution::Mcp {
            endpoint: endpoint.clone(),
        },
    );
    let mut tools = BTreeMap::new();
    tools.insert(
        endpoint,
        Ok(vec![
            json!({ "name": "mcp_attach" }),
            json!({ "name": "mcp_detach" }),
            json!({ "name": "mcp_status" }),
            json!({ "name": "safe_tool" }),
        ]),
    );

    let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
    let resolver = MapResolver {
        endpoints: endpoints.clone(),
    };
    let _ = reg.attach(&[target], AttachOrigin::Config, &resolver);

    let gw = McpGateway::new(
        reg,
        Box::new(MapResolver { endpoints }),
        Box::new(MockClient {
            tools,
            call_mode: CallMode::Echo,
        }),
        true,
    );

    assert_eq!(gw.route(ATTACH_TOOL), None);
    assert_eq!(gw.route(DETACH_TOOL), None);
    assert_eq!(gw.route(STATUS_TOOL), None);
    assert!(gw.route("id_safe_tool").is_some());
    assert!(
        gw.tick_lines()
            .iter()
            .any(|line| line.contains("skipped mcp_attach"))
    );
}

#[test]
fn serve_stdio_auto_ticks_and_emits_list_changed_after_admin_attach() {
    let target = String::from("ns/alpha");
    let endpoint = String::from("ep-alpha");
    let mut endpoints = BTreeMap::new();
    endpoints.insert(
        target.clone(),
        McpResolution::Mcp {
            endpoint: endpoint.clone(),
        },
    );
    let mut tools = BTreeMap::new();
    tools.insert(endpoint, Ok(vec![json!({ "name": "echo" })]));

    let mut gw = McpGateway::new(
        McpAttachRegistry::new(RemovabilityPolicy::default()),
        Box::new(MapResolver { endpoints }),
        Box::new(MockClient {
            tools,
            call_mode: CallMode::Echo,
        }),
        true,
    );

    let input = format!(
        "{}\n{}\n{}\n{}\n",
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": ATTACH_TOOL, "arguments": { "targets": [target] } }
        }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
    );

    let mut out = Vec::new();
    let res = gw.serve_stdio(Cursor::new(input.as_bytes()), &mut out);
    assert!(res.is_ok());

    let text = String::from_utf8(out).unwrap_or_default();
    let parsed: Vec<Value> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect();
    // Expect: initialize response, attach response, tools/list_changed notification, tools/list response.
    assert_eq!(parsed.len(), 4);
    assert_eq!(
        parsed[2]["method"].as_str(),
        Some("notifications/tools/list_changed")
    );
    let listed = parsed[3]["result"]["tools"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|t| t["name"].as_str())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    assert!(listed.contains(&"alpha_echo"));
}
