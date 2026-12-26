//! Cross-module property-based tests for `mcp_attach`, `mcp_bridge`, and
//! `mcp_gateway` in `id-caps`.
//!
//! Run 74 (`085628z`) — `Refs #20785`, `Refs #4403`.
//! Covers attach staging/tick snapshot isolation, origin removability policies,
//! gateway alias normalization, reserved admin tool protection, notification
//! gating, upstream inventory retention, JSON-RPC error codes, bridge v1
//! definition pinning/termination, join preflight forwarding, `program.invoke`
//! hex encoding round-trips, and frame observation / `screen.read` draining.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, ToolDefinition,
    v1_tool_definitions,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS,
    STATUS_TOOL, alias_for,
};
use proptest::prelude::*;
use serde_json::{Value, json};

#[derive(Debug)]
struct MapResolver {
    entries: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for MapResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.entries
            .get(target)
            .cloned()
            .unwrap_or_else(|| McpResolution::Unresolved {
                reason: "not found".to_owned(),
            })
    }
}

#[derive(Clone, Debug)]
struct StubEndpointClient {
    tools: Arc<Mutex<BTreeMap<String, Vec<Value>>>>,
    fail_list: Arc<AtomicBool>,
    call_mode: Arc<Mutex<CallMode>>,
    calls: Arc<Mutex<Vec<(String, String, Value)>>>,
}

#[derive(Clone, Debug)]
enum CallMode {
    Ok(Value),
    Rpc(Value),
    Transport(String),
}

impl StubEndpointClient {
    fn new(tools: BTreeMap<String, Vec<Value>>) -> Self {
        Self {
            tools: Arc::new(Mutex::new(tools)),
            fail_list: Arc::new(AtomicBool::new(false)),
            call_mode: Arc::new(Mutex::new(CallMode::Ok(
                json!({ "content": [{ "type": "text", "text": "ok" }], "isError": false }),
            ))),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl McpEndpointClient for StubEndpointClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        if self.fail_list.load(Ordering::SeqCst) {
            return Err("simulated upstream outage".to_owned());
        }
        let guard = self
            .tools
            .lock()
            .map_err(|_| "tools mutex poisoned".to_owned())?;
        Ok(guard.get(endpoint).cloned().unwrap_or_default())
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push((endpoint.to_owned(), tool.to_owned(), arguments));
        }
        let mode = self
            .call_mode
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_else(|_| CallMode::Transport("call_mode mutex poisoned".to_owned()));
        match mode {
            CallMode::Ok(val) => Ok(val),
            CallMode::Rpc(err) => Err(McpUpstreamError::Rpc(err)),
            CallMode::Transport(msg) => Err(McpUpstreamError::Transport(msg)),
        }
    }
}

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

fn arb_policy() -> impl Strategy<Value = RemovabilityPolicy> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(cfg, flg, adm, flt)| {
            RemovabilityPolicy::default()
                .with(AttachOrigin::Config, cfg)
                .with(AttachOrigin::Flag, flg)
                .with(AttachOrigin::AdminRuntime, adm)
                .with(AttachOrigin::FleetBoot, flt)
        },
    )
}

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

fn decode_lowercase_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

proptest! {
    /// 1. Every input target in `McpAttachRegistry::attach` lands in exactly one
    ///    report bucket, prior tick snapshots stay immutable across later ticks,
    ///    and an empty tick reports `list_changed == false`.
    #[test]
    fn attach_partition_and_tick_snapshot_isolation(
        mcp_targets in prop::collection::vec(arb_slug(), 1..6),
        not_mcp_targets in prop::collection::vec(arb_slug(), 0..4),
        unresolved_targets in prop::collection::vec(arb_slug(), 0..4),
        blank_count in 0usize..3,
        origin in arb_origin(),
    ) {
        let mut map = BTreeMap::new();
        for t in &mcp_targets {
            map.insert(
                t.clone(),
                McpResolution::Mcp {
                    endpoint: format!("ep://{t}"),
                },
            );
        }
        for t in &not_mcp_targets {
            map.entry(t.clone()).or_insert(McpResolution::NotMcp);
        }
        for t in &unresolved_targets {
            map.entry(t.clone()).or_insert_with(|| McpResolution::Unresolved {
                reason: "missing".to_owned(),
            });
        }
        let resolver = MapResolver { entries: map };
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());

        let mut raw_inputs = Vec::new();
        for t in &mcp_targets {
            raw_inputs.push(format!("  {t}  "));
        }
        for t in &not_mcp_targets {
            raw_inputs.push(t.clone());
        }
        for t in &unresolved_targets {
            raw_inputs.push(t.clone());
        }
        for i in 0..blank_count {
            raw_inputs.push(" ".repeat(i));
        }

        let report = reg.attach(&raw_inputs, origin, &resolver);
        let total = report.staged.len()
            + report.already_attached.len()
            + report.not_mcp.len()
            + report.unresolved.len()
            + report.invalid.len();
        prop_assert_eq!(total, raw_inputs.len());
        prop_assert_eq!(report.invalid.len(), blank_count);

        let snap1 = reg.begin_tick();
        prop_assert_eq!(snap1.tick, 1);
        prop_assert!(snap1.list_changed);
        let snap1_clone = snap1.clone();

        // No-op tick reports list_changed == false and leaves snap1 untouched.
        let snap2 = reg.begin_tick();
        prop_assert_eq!(snap2.tick, 2);
        prop_assert!(!snap2.list_changed);
        prop_assert_eq!(&snap1, &snap1_clone);
        prop_assert_eq!(&snap1.entries, &snap2.entries);
    }

    /// 2. `RemovabilityPolicy` governs every `AttachOrigin` accurately, unknown
    ///    targets return `NotAttached`, and detach+reattach before `begin_tick`
    ///    stages a replacement cleanly.
    #[test]
    fn removability_policy_and_restage_origin_matrix(
        policy in arb_policy(),
        origin in arb_origin(),
        target in arb_slug(),
    ) {
        let mut entries = BTreeMap::new();
        entries.insert(
            target.clone(),
            McpResolution::Mcp {
                endpoint: format!("ep://{target}/v1"),
            },
        );
        let resolver = MapResolver { entries };
        let mut reg = McpAttachRegistry::new(policy.clone());

        prop_assert_eq!(reg.detach(&target), Err(McpDetachRefusal::NotAttached));
        prop_assert_eq!(reg.detach("   "), Err(McpDetachRefusal::NotAttached));

        let rep = reg.attach([&target], origin, &resolver);
        prop_assert_eq!(rep.staged, vec![target.clone()]);
        let snap1 = reg.begin_tick();
        prop_assert!(snap1.get(&target).is_some());

        let detach_res = reg.detach(&target);
        if policy.removable(origin) {
            prop_assert_eq!(&detach_res, &Ok(()));
            // Re-attaching before begin_tick() overrides staged detach.
            let mut entries2 = BTreeMap::new();
            entries2.insert(
                target.clone(),
                McpResolution::Mcp {
                    endpoint: format!("ep://{target}/v2"),
                },
            );
            let resolver2 = MapResolver { entries: entries2 };
            let rep2 = reg.attach([&target], AttachOrigin::AdminRuntime, &resolver2);
            prop_assert_eq!(rep2.staged, vec![target.clone()]);
            let snap2 = reg.begin_tick();
            prop_assert!(snap2.list_changed);
            let updated = snap2.get(&target);
            prop_assert!(updated.is_some());
            if let Some(entry) = updated {
                prop_assert_eq!(&entry.endpoint, &format!("ep://{target}/v2"));
                prop_assert_eq!(entry.origin, AttachOrigin::AdminRuntime);
            }
        } else {
            prop_assert!(matches!(&detach_res, Err(McpDetachRefusal::NotRemovable { .. })), "expected NotRemovable");
            if let Err(err) = detach_res {
                prop_assert!(err.to_string().contains(origin.as_str()));
            }
        }
    }

    /// 3. `alias_for` always yields a non-empty, <=24-char lowercase ASCII
    ///    alphanumeric/underscore identifier (never all underscores), and admin
    ///    tool names cannot be shadowed by upstream tools when `admin_tools` is on.
    #[test]
    fn gateway_alias_normalization_and_route_reservation(
        raw_target in ".{0,64}",
        admin_tools in any::<bool>(),
    ) {
        let alias = alias_for(&raw_target);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.chars().count() <= 24);
        prop_assert!(
            alias
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        );
        prop_assert!(!alias.trim_matches('_').is_empty());

        // Check reservation of `id_mcp_attach` via target "id" + tool "mcp_attach".
        let mut res_map = BTreeMap::new();
        res_map.insert(
            "ns/id".to_owned(),
            McpResolution::Mcp {
                endpoint: "ep://id".to_owned(),
            },
        );
        let resolver = Box::new(MapResolver { entries: res_map });
        let mut tools = BTreeMap::new();
        tools.insert(
            "ep://id".to_owned(),
            vec![
                json!({ "name": "mcp_attach" }),
                json!({ "name": "mcp_detach" }),
                json!({ "name": "mcp_status" }),
                json!({ "name": "safe_op" }),
            ],
        );
        let client = Box::new(StubEndpointClient::new(tools));
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let _ = reg.attach(["ns/id"], AttachOrigin::Flag, resolver.as_ref());

        let gw = McpGateway::new(reg, resolver, client, admin_tools);
        prop_assert!(gw.route("id_safe_op").is_some());
        if admin_tools {
            prop_assert!(gw.route(ATTACH_TOOL).is_none());
            prop_assert!(gw.route(DETACH_TOOL).is_none());
            prop_assert!(gw.route(STATUS_TOOL).is_none());
        } else {
            prop_assert!(gw.route(ATTACH_TOOL).is_some());
            prop_assert!(gw.route(DETACH_TOOL).is_some());
            prop_assert!(gw.route(STATUS_TOOL).is_some());
        }
    }

    /// 4. `tools/list_changed` notifications are gated on `notifications/initialized`,
    ///    emitted at most once per real change, and previously captured `McpRoute`
    ///    values remain callable after the target detaches in a later tick.
    #[test]
    fn gateway_tick_notification_gating_and_route_stability(
        target in arb_slug(),
        tool_name in "[a-z][a-z0-9_]{1,10}",
    ) {
        let ep = format!("ep://{target}");
        let mut res_map = BTreeMap::new();
        res_map.insert(
            target.clone(),
            McpResolution::Mcp {
                endpoint: ep.clone(),
            },
        );
        let resolver = Box::new(MapResolver { entries: res_map });
        let mut tools = BTreeMap::new();
        tools.insert(ep.clone(), vec![json!({ "name": tool_name })]);
        let client_handle = StubEndpointClient::new(tools);
        let client = Box::new(client_handle.clone());

        let reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let mut gw = McpGateway::new(reg, resolver, client, true);

        // Attach via admin tool and tick BEFORE notifications/initialized.
        let attach_req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": ATTACH_TOOL,
                "arguments": { "targets": [target.clone()] }
            }
        });
        let resp = gw.handle_line(&attach_req.to_string());
        prop_assert!(resp.is_some());
        prop_assert!(gw.tick());
        // Not initialized yet -> must stay None.
        prop_assert!(gw.take_notification().is_none());

        // Send notifications/initialized -> notification (no response), then exactly one list_changed.
        let init_notif = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        prop_assert!(gw.handle_line(&init_notif.to_string()).is_none());
        let first_notif = gw.take_notification();
        prop_assert_eq!(
            first_notif,
            Some(json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" }))
        );
        prop_assert!(gw.take_notification().is_none());

        let merged_name = format!("{}_{tool_name}", alias_for(&target));
        let route = gw.route(&merged_name);
        prop_assert!(route.is_some());

        // Detach and tick, then invoke the previously captured route.
        prop_assert_eq!(gw.registry_mut().detach(&target), Ok(()));
        prop_assert!(gw.tick());
        prop_assert!(gw.route(&merged_name).is_none());
        if let Some(captured) = route {
            let call_res = gw.call_route(&captured, json!({ "k": 1 }));
            prop_assert!(call_res.is_ok());
            if let Ok(calls) = client_handle.calls.lock() {
                prop_assert_eq!(calls.len(), 1);
                prop_assert_eq!(&calls[0].0, &ep);
                prop_assert_eq!(&calls[0].1, &tool_name);
            }
        }
    }

    /// 5. JSON-RPC protocol negotiation echoes supported versions, falls back to
    ///    `PROTOCOL_VERSIONS[0]` for unknown versions, and returns standard error
    ///    codes (-32700, -32600, -32601, -32602).
    #[test]
    fn gateway_jsonrpc_protocol_negotiation_and_error_codes(
        ver_idx in 0usize..5,
        unknown_method in "[a-z]{3,12}/[a-z]{3,12}",
        req_id in 1i64..10_000,
    ) {
        prop_assume!(
            unknown_method != "tools/list"
                && unknown_method != "tools/call"
                && unknown_method != "notifications/initialized"
        );
        let resolver = Box::new(MapResolver {
            entries: BTreeMap::new(),
        });
        let client = Box::new(StubEndpointClient::new(BTreeMap::new()));
        let mut gw = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            resolver,
            client,
            false,
        );

        let asked = PROTOCOL_VERSIONS.get(ver_idx).copied().unwrap_or("1999-01-01");
        let expected_ver = if PROTOCOL_VERSIONS.contains(&asked) {
            asked
        } else {
            PROTOCOL_VERSIONS[0]
        };
        let init_line = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "initialize",
            "params": { "protocolVersion": asked }
        })
        .to_string();
        let init_resp = gw.handle_line(&init_line);
        prop_assert!(init_resp.is_some());
        if let Some(v) = init_resp {
            prop_assert_eq!(v["result"]["protocolVersion"].as_str(), Some(expected_ver));
        }

        // Parse error (-32700)
        if let Some(v) = gw.handle_line("{not valid json") {
            prop_assert_eq!(v["error"]["code"].as_i64(), Some(-32700));
        } else {
            return Err(TestCaseError::fail("expected -32700 parse error"));
        }

        // Non-object JSON (-32600)
        if let Some(v) = gw.handle_line("[1, 2, 3]") {
            prop_assert_eq!(v["error"]["code"].as_i64(), Some(-32600));
        } else {
            return Err(TestCaseError::fail("expected -32600 invalid request"));
        }

        // Unknown method (-32601)
        let unknown_line = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": unknown_method
        })
        .to_string();
        if let Some(v) = gw.handle_line(&unknown_line) {
            prop_assert_eq!(v["error"]["code"].as_i64(), Some(-32601));
        } else {
            return Err(TestCaseError::fail("expected -32601 method not found"));
        }

        // Unknown tool in tools/call (-32602)
        let bad_call = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "tools/call",
            "params": { "name": "nonexistent_tool" }
        })
        .to_string();
        if let Some(v) = gw.handle_line(&bad_call) {
            prop_assert_eq!(v["error"]["code"].as_i64(), Some(-32602));
        } else {
            return Err(TestCaseError::fail("expected -32602 invalid params"));
        }
    }

    /// 6. Upstream `list_tools` failure preserves the last known inventory, while
    ///    `McpUpstreamError::Rpc` passes through verbatim and `Transport` maps
    ///    to an `isError: true` text tool result.
    #[test]
    fn gateway_upstream_failure_preserves_last_inventory(
        target in arb_slug(),
        tool_name in "[a-z][a-z0-9_]{1,10}",
        err_msg in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        let ep = format!("ep://{target}");
        let mut res_map = BTreeMap::new();
        res_map.insert(
            target.clone(),
            McpResolution::Mcp {
                endpoint: ep.clone(),
            },
        );
        let resolver = Box::new(MapResolver { entries: res_map });
        let mut tools = BTreeMap::new();
        tools.insert(ep, vec![json!({ "name": tool_name })]);
        let client_handle = StubEndpointClient::new(tools);
        let client = Box::new(client_handle.clone());

        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let _ = reg.attach([&target], AttachOrigin::Flag, resolver.as_ref());
        let mut gw = McpGateway::new(reg, resolver, client, false);

        let merged = format!("{}_{tool_name}", alias_for(&target));
        prop_assert!(gw.route(&merged).is_some());

        // Simulate upstream list outage on next tick: inventory & route stay intact.
        client_handle.fail_list.store(true, Ordering::SeqCst);
        prop_assert!(!gw.tick());
        prop_assert!(gw.route(&merged).is_some());
        prop_assert!(gw.tick_lines().iter().any(|l| l.contains("kept its last list")));

        // Upstream Transport error -> JSON-RPC success with isError: true.
        if let Ok(mut mode) = client_handle.call_mode.lock() {
            *mode = CallMode::Transport(err_msg.clone());
        }
        let call_line = json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": { "name": merged.clone(), "arguments": {} }
        })
        .to_string();
        if let Some(resp) = gw.handle_line(&call_line) {
            prop_assert_eq!(resp["result"]["isError"].as_bool(), Some(true));
            let text = resp["result"]["content"][0]["text"].as_str().unwrap_or("");
            prop_assert!(text.contains(&target));
            prop_assert!(text.contains(&err_msg));
        } else {
            return Err(TestCaseError::fail("expected transport error tool result"));
        }

        // Upstream Rpc error -> JSON-RPC error object passed through.
        let rpc_err = json!({ "code": -32001, "message": err_msg });
        if let Ok(mut mode) = client_handle.call_mode.lock() {
            *mode = CallMode::Rpc(rpc_err.clone());
        }
        if let Some(resp) = gw.handle_line(&call_line) {
            prop_assert_eq!(&resp["error"], &rpc_err);
        } else {
            return Err(TestCaseError::fail("expected passed-through rpc error"));
        }
    }

    /// 7. `v1_tool_definitions` excludes all `FORBIDDEN_TOOL_NAMES`, and any
    ///    definition mutation permanently terminates a `BridgeSession`.
    #[test]
    fn bridge_v1_surface_forbids_privileged_tools_and_pins_order(
        extra_name in "[a-z]{3,10}\\.[a-z]{3,10}",
        swap_a in 0usize..7,
        swap_b in 0usize..7,
    ) {
        let defs = v1_tool_definitions();
        prop_assert_eq!(defs.len(), 7);
        for forbidden in FORBIDDEN_TOOL_NAMES {
            prop_assert!(defs.iter().all(|d| d.name != forbidden));
        }

        let mut session = match BridgeSession::start(&defs) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("start failed: {e:?}"))),
        };
        prop_assert!(!session.is_terminated());
        prop_assert_eq!(session.verify_definitions(&defs), Ok(()));

        let mut tampered = defs.clone();
        if swap_a != swap_b {
            tampered.swap(swap_a, swap_b);
        } else {
            tampered.push(ToolDefinition {
                name: extra_name,
                command: "noop".to_owned(),
                ceiling: "noop".to_owned(),
            });
        }

        let mismatch = session.verify_definitions(&tampered);
        match mismatch {
            Err(BridgeError::DefinitionChanged { expected, actual }) => {
                prop_assert_eq!(expected, session.pinned_definition_hash());
                prop_assert_ne!(expected, actual);
            }
            other => return Err(TestCaseError::fail(format!("expected DefinitionChanged, got {other:?}"))),
        }
        prop_assert!(session.is_terminated());
        // Even presenting the original definitions stays permanently failed, and tool calls fail with Terminated.
        prop_assert!(session.verify_definitions(&defs).is_err());
        prop_assert_eq!(
            session.tool_action("world.join", &json!({ "capability": "cap-1" })),
            Err(BridgeError::Terminated)
        );
    }

    /// 8. `BridgeSession` enforces join-before-use, forwards optional preflight
    ///    keys verbatim (rejecting non-strings), rejects duplicate joins, and
    ///    resets joined/subscribed state on `world.leave`.
    #[test]
    fn bridge_session_lifecycle_and_join_preflight_forwarding(
        cap in "[a-zA-Z0-9_-]{4,32}",
        after in prop::option::of(any::<u64>()),
        mod_hash in prop::option::of("[0-9a-f]{16,64}"),
        rel_id in prop::option::of("[a-z0-9:_-]{4,32}"),
    ) {
        let defs = v1_tool_definitions();
        let mut session = match BridgeSession::start(&defs) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("start failed: {e:?}"))),
        };

        for gated in [
            "world.leave",
            "screen.read",
            "screen.subscribe",
            "object.inspect",
            "program.invoke",
            "chat.post",
        ] {
            prop_assert_eq!(
                session.tool_action(gated, &json!({})),
                Err(BridgeError::NotJoined { tool: gated })
            );
        }

        // Non-string preflight key must fail without marking session joined.
        let bad_join = json!({
            "capability": cap,
            "expected_module_hash": 12345
        });
        prop_assert!(matches!(
            session.tool_action("world.join", &bad_join),
            Err(BridgeError::InvalidArguments { tool: "world.join", .. })
        ), "expected InvalidArguments world.join");
        prop_assert!(!session.is_joined());

        let mut join_args = json!({ "capability": cap });
        if let Some(seq) = after {
            join_args["after"] = json!(seq);
        }
        if let Some(ref mh) = mod_hash {
            join_args["expected_module_hash"] = json!(mh);
        }
        if let Some(ref ri) = rel_id {
            join_args["expected_release_identity"] = json!(ri);
        }

        let action = session.tool_action("world.join", &join_args);
        match action {
            Ok(ToolAction::SendFrame(frame)) => {
                prop_assert_eq!(frame["type"].as_str(), Some("join"));
                prop_assert_eq!(frame["capability"].as_str(), Some(cap.as_str()));
                prop_assert_eq!(frame["agent_profile"].as_bool(), Some(true));
                prop_assert_eq!(frame.get("expected_module_hash").and_then(Value::as_str), mod_hash.as_deref());
                prop_assert_eq!(frame.get("expected_release_identity").and_then(Value::as_str), rel_id.as_deref());
            }
            other => return Err(TestCaseError::fail(format!("expected SendFrame join, got {other:?}"))),
        }
        prop_assert!(session.is_joined());
        prop_assert_eq!(
            session.tool_action("world.join", &join_args),
            Err(BridgeError::AlreadyJoined)
        );

        session.observe_frame(&json!({ "type": "screen_subscription", "view_revision": 4 }));
        prop_assert!(session.is_subscribed());
        prop_assert_eq!(session.tool_action("world.leave", &json!({})), Ok(ToolAction::Close));
        prop_assert!(!session.is_joined());
        prop_assert!(!session.is_subscribed());
    }

    /// 9. `program.invoke` hex-encodes arbitrary UTF-8 payloads losslessly in
    ///    lowercase hex and rejects empty `program`/`object`; `screen.subscribe`
    ///    validates required region/event_classes shapes.
    #[test]
    fn bridge_program_invoke_hex_roundtrip_and_subscribe_validation(
        program in "[a-z][a-z0-9_-]{0,12}",
        object in "[a-z][a-z0-9_-]{0,12}",
        payload in ".*",
        rev in prop::option::of(any::<u64>()),
    ) {
        let defs = v1_tool_definitions();
        let mut session = match BridgeSession::start(&defs) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("start failed: {e:?}"))),
        };
        let _ = session.tool_action("world.join", &json!({ "capability": "c" }));

        let mut args = json!({
            "program": program,
            "object": object,
            "arguments": payload
        });
        if let Some(r) = rev {
            args["screen_revision"] = json!(r);
        }

        match session.tool_action("program.invoke", &args) {
            Ok(ToolAction::SendFrame(frame)) => {
                prop_assert_eq!(frame["type"].as_str(), Some("input"));
                let hex = frame["data_hex"].as_str().unwrap_or("");
                prop_assert_eq!(hex.len(), payload.len() * 2);
                let decoded = decode_lowercase_hex(hex);
                prop_assert_eq!(decoded.as_deref(), Some(payload.as_bytes()));
                prop_assert_eq!(frame.get("screen_revision").and_then(Value::as_u64), rev);
            }
            other => return Err(TestCaseError::fail(format!("expected SendFrame input, got {other:?}"))),
        }

        // Empty program or empty object must be rejected.
        prop_assert!(matches!(
            session.tool_action(
                "program.invoke",
                &json!({ "program": "", "object": "o", "arguments": "" })
            ),
            Err(BridgeError::InvalidArguments { tool: "program.invoke", .. })
        ), "expected InvalidArguments program.invoke empty program");
        prop_assert!(matches!(
            session.tool_action(
                "program.invoke",
                &json!({ "program": "p", "object": "", "arguments": "" })
            ),
            Err(BridgeError::InvalidArguments { tool: "program.invoke", .. })
        ), "expected InvalidArguments program.invoke empty object");

        // screen.subscribe with neither region nor event_classes must fail.
        prop_assert!(matches!(
            session.tool_action("screen.subscribe", &json!({})),
            Err(BridgeError::InvalidArguments { tool: "screen.subscribe", .. })
        ), "expected InvalidArguments screen.subscribe");
    }

    /// 10. Full `view` frames update `screen_text`, patch `view` frames preserve
    ///     `screen_text` while advancing `view_revision`, and `screen.read`
    ///     drains `pending_changes` while retaining `objects` for `object.inspect`.
    #[test]
    fn bridge_frame_observation_and_screen_read_draining(
        full_text in "[a-zA-Z0-9 _-]{1,40}",
        chat_msg in "[a-zA-Z0-9 _-]{1,32}",
        entity_id in "[a-z][a-z0-9_]{1,12}",
        rev1 in 1u64..1000,
        rev2 in 1001u64..2000,
    ) {
        let defs = v1_tool_definitions();
        let mut session = match BridgeSession::start(&defs) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("start failed: {e:?}"))),
        };
        let _ = session.tool_action("world.join", &json!({ "capability": "c" }));

        session.observe_frame(&json!({
            "type": "view",
            "view_revision": rev1,
            "data": full_text
        }));
        prop_assert_eq!(session.screen_text(), Some(full_text.as_str()));
        prop_assert_eq!(session.view_revision(), rev1);

        // Patch view updates revision but must NOT overwrite full screen_text.
        session.observe_frame(&json!({
            "type": "view",
            "view_revision": rev2,
            "data": "",
            "patch": { "op": "noop" }
        }));
        prop_assert_eq!(session.screen_text(), Some(full_text.as_str()));
        prop_assert_eq!(session.view_revision(), rev2);

        // Semantic diff records both object_changed and chat_posted.
        session.observe_frame(&json!({
            "type": "semantic_diff",
            "view_revision": rev2,
            "changes": [
                { "kind": "object_changed", "entity_ref": entity_id, "state": "open" },
                { "kind": "chat_posted", "text": chat_msg }
            ]
        }));
        prop_assert_eq!(session.pending_changes().len(), 2);

        match session.tool_action("screen.read", &json!({})) {
            Ok(ToolAction::Local(rendered)) => {
                prop_assert!(rendered.contains(&full_text));
                let chat_line = format!("chat_posted: {chat_msg}");
                prop_assert!(rendered.contains(&chat_line));
            }
            other => return Err(TestCaseError::fail(format!("expected Local screen.read, got {other:?}"))),
        }
        // Drained after screen.read, while object_changed remains inspectable.
        prop_assert!(session.pending_changes().is_empty());
        match session.tool_action("object.inspect", &json!({ "entity_ref": entity_id })) {
            Ok(ToolAction::Local(obj_text)) => {
                prop_assert!(obj_text.contains("object_changed"));
                prop_assert!(obj_text.contains(&entity_id));
            }
            other => return Err(TestCaseError::fail(format!("expected Local object.inspect, got {other:?}"))),
        }
    }
}
