//! Cross-module property-based tests for `governance`, `mcp_gateway`, and
//! `ws_connect` (audit batch `2026-12-24T22:44:38Z`).
//!
//! Covers:
//! - Boolean lattice, non-escalation attenuation, and wire-name parsing in
//!   `governance`
//! - Alias normalization idempotency, tick-boundary route visibility, and
//!   protocol version negotiation in `mcp_gateway`
//! - WebSocket/TCP argument validation, subprotocol negotiation, and payload
//!   size ceilings in `ws_connect`

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use id_caps::governance::GovernanceScopes;
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS, alias_for,
};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_SEND_BYTES,
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS,
    MIN_WS_IDLE_TIMEOUT_MS, NetProtocol, WsPayload, check_negotiated_protocol, validate_net_close,
    validate_net_connect, validate_net_send, validate_ws_close, validate_ws_connect,
    validate_ws_send, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;
use serde_json::{Value, json};

struct StaticResolver;

impl McpPublicationResolver for StaticResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        McpResolution::Mcp {
            endpoint: format!("iroh://{target}"),
        }
    }
}

#[derive(Clone, Default)]
struct StaticClient {
    tools: Rc<RefCell<BTreeMap<String, Vec<String>>>>,
}

impl McpEndpointClient for StaticClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(self
            .tools
            .borrow()
            .get(endpoint)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|name| json!({ "name": name }))
            .collect())
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        _arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Ok(json!({ "content": [{ "type": "text", "text": format!("{endpoint}:{tool}") }] }))
    }
}

proptest! {
    #[test]
    fn governance_scopes_form_bounded_lattice_and_never_escalate(
        raw_a in any::<u16>(),
        raw_b in any::<u16>(),
        raw_c in any::<u16>(),
    ) {
        let all_bits = GovernanceScopes::all_recognized().bits();
        let a_opt = GovernanceScopes::from_bits(raw_a);
        prop_assert_eq!(a_opt.is_some(), raw_a & !all_bits == 0);

        let a = GovernanceScopes::from_bits(raw_a & all_bits).unwrap_or(GovernanceScopes::EMPTY);
        let b = GovernanceScopes::from_bits(raw_b & all_bits).unwrap_or(GovernanceScopes::EMPTY);
        let c = GovernanceScopes::from_bits(raw_c & all_bits).unwrap_or(GovernanceScopes::EMPTY);

        // Commutativity, associativity, idempotence, and identity of implied().
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert_eq!(a.implied(), a);

        // Attenuation requires DELEGATE and subset; never manufactures SUCCEED or any new bit.
        let att = a.attenuate(b);
        if a.contains(GovernanceScopes::DELEGATE) && a.contains(b) {
            prop_assert_eq!(att, Some(b));
            if !a.is_successor() {
                prop_assert!(!b.is_successor());
            }
        } else {
            prop_assert_eq!(att, None);
        }

        // Moderator preset never carries SUCCEED.
        if let Some(m) = GovernanceScopes::from_role("moderator") {
            prop_assert_eq!(m, GovernanceScopes::MODERATION);
            prop_assert!(m.is_moderator());
            prop_assert!(!m.is_successor());
        } else {
            prop_assert!(false, "moderator role preset must exist");
        }
        prop_assert_eq!(GovernanceScopes::from_names(["unknown_action"]), None);
    }

    #[test]
    fn mcp_gateway_alias_is_normalized_bounded_and_idempotent(
        target in ".*",
    ) {
        let alias = alias_for(&target);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(alias.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        prop_assert!(!alias.trim_matches('_').is_empty());
        prop_assert_eq!(alias_for(&alias), alias);
    }

    #[test]
    fn mcp_gateway_respects_tick_boundary_and_protocol_negotiation(
        seg in "[a-z][a-z0-9]{1,8}",
        tool in "[a-z][a-z0-9_]{1,8}",
        req_ver in "[0-9]{4}-[0-9]{2}-[0-9]{2}",
    ) {
        let target = format!("team/{seg}");
        let endpoint = format!("iroh://{target}");
        let client = StaticClient::default();
        client.tools.borrow_mut().insert(endpoint, vec![tool.clone()]);

        let mut gw = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(StaticResolver),
            Box::new(client),
            false,
        );
        let merged_name = format!("{}_{}", alias_for(&target), tool);

        // Staged attach is not visible until tick().
        let _ = gw.registry_mut().attach([target.as_str()], AttachOrigin::Flag, &StaticResolver);
        prop_assert!(gw.route(&merged_name).is_none());

        let changed = gw.tick();
        prop_assert!(changed);
        prop_assert!(gw.route(&merged_name).is_some());

        // Initialize negotiates a supported protocol version.
        let init_line = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": req_ver }
        })
        .to_string();
        let resp = gw.handle_line(&init_line);
        prop_assert!(resp.is_some());
        if let Some(val) = resp {
            let negotiated = val
                .pointer("/result/protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("");
            prop_assert!(PROTOCOL_VERSIONS.contains(&negotiated));
        }
    }

    #[test]
    fn ws_connect_validates_urls_protocols_and_bounds(
        use_wss in any::<bool>(),
        host in "[a-z][a-z0-9]{1,10}",
        proto_count in 0usize..=MAX_WS_CONNECT_PROTOCOLS,
        msg_bytes in 1u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
    ) {
        let scheme = if use_wss { "wss" } else { "ws" };
        let url = format!("{scheme}://{host}.example/stream");
        prop_assert_eq!(validate_ws_url(&url), Some(format!("{host}.example")));

        // Credentials and fragments are always refused.
        prop_assert_eq!(validate_ws_url(&format!("{scheme}://u:p@{host}.example/")), None);
        prop_assert_eq!(validate_ws_url(&format!("{scheme}://{host}.example/#frag")), None);
        prop_assert_eq!(validate_ws_url(&format!("https://{host}.example/")), None);

        // Allowlist check admits the matching host: the entry is a
        // bare host and the http twin is derived from the ws URL inside.
        { let __prop_ok = (ws_entry_admits(&format!("{host}.example"), &url)); prop_assert!(__prop_ok); };

        let protocols: Vec<String> = (0..proto_count).map(|i| format!("proto-{i}")).collect();
        let args = json!({
            "url": url,
            "protocols": protocols,
            "max_message_bytes": msg_bytes,
            "idle_timeout_ms": idle_ms,
        });
        let validated = validate_ws_connect(&args);
        prop_assert!(validated.is_ok());
        if let Ok(ws) = validated {
            prop_assert_eq!(ws.max_message_bytes, msg_bytes);
            prop_assert_eq!(ws.idle_timeout_ms, idle_ms);
            prop_assert_eq!(ws.protocols.len(), proto_count);
        }

        // Defaults when optional fields omitted.
        let default_args = json!({ "url": format!("{scheme}://{host}.example/ws") });
        if let Ok(ws) = validate_ws_connect(&default_args) {
            prop_assert_eq!(ws.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
            prop_assert_eq!(ws.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);
        } else {
            prop_assert!(false, "default ws_connect args should validate");
        }

        // Out-of-range message cap and idle timeout fail closed.
        { let __prop_ok = (validate_ws_connect(&json!({
            "url": format!("{scheme}://{host}.example/ws"),
            "max_message_bytes": 0,
        })).is_err()); prop_assert!(__prop_ok); };
        { let __prop_ok = (validate_ws_connect(&json!({
            "url": format!("{scheme}://{host}.example/ws"),
            "idle_timeout_ms": MAX_WS_IDLE_TIMEOUT_MS + 1,
        })).is_err()); prop_assert!(__prop_ok); };

        // Subprotocol negotiation: None always ok; offered ok; unoffered fails.
        prop_assert_eq!(check_negotiated_protocol(&protocols, None), Ok(None));
        if let Some(first) = protocols.first() {
            prop_assert_eq!(
                check_negotiated_protocol(&protocols, Some(first.as_str())),
                Ok(Some(first.clone()))
            );
        }
        prop_assert!(check_negotiated_protocol(&protocols, Some("unoffered-proto")).is_err());
    }

    #[test]
    fn net_connect_and_send_close_enforce_bounds_and_xor_payload(
        host in "[a-z][a-z0-9]{1,10}",
        port in 1u32..=65535u32,
        use_tcp in any::<bool>(),
        socket in any::<u64>(),
        text_len in 0usize..64usize,
    ) {
        let proto = if use_tcp { "tcp" } else { "tls" };
        let res = validate_net_connect(&json!({
            "host": format!("{host}.example"),
            "port": port,
            "protocol": proto,
        }));
        prop_assert!(res.is_ok());
        if let Ok(nc) = res {
            prop_assert_eq!(u32::from(nc.port), port);
            prop_assert_eq!(nc.protocol, if use_tcp { NetProtocol::Tcp } else { NetProtocol::Tls });
        }

        // Port 0 and > 65535 fail closed.
        { let __prop_ok = (validate_net_connect(&json!({ "host": "a.example", "port": 0 })).is_err()); prop_assert!(__prop_ok); };
        { let __prop_ok = (validate_net_connect(&json!({ "host": "a.example", "port": 65536 })).is_err()); prop_assert!(__prop_ok); };

        // ws.send requires strictly one of text or data.
        let msg = "a".repeat(text_len);
        let ok_text = validate_ws_send(&json!({ "socket": socket, "text": msg }));
        prop_assert!(matches!(ok_text, Ok(ref s) if s.socket == socket && matches!(s.payload, WsPayload::Text(_))), "expected Ok(ref)");
        { let __prop_ok = (validate_ws_send(&json!({ "socket": socket })).is_err()); prop_assert!(__prop_ok); };
        { let __prop_ok = (validate_ws_send(&json!({ "socket": socket, "text": "x", "data": "eA==" })).is_err()); prop_assert!(__prop_ok); };

        // net.send enforces MAX_NET_SEND_BYTES and close round-trips socket id.
        let ok_net = validate_net_send(&json!({ "socket": socket, "data": "AAAA" }));
        prop_assert_eq!(ok_net, Ok((socket, "AAAA".to_owned())));
        let oversized = "A".repeat((MAX_NET_SEND_BYTES / 3 + 2) * 4);
        { let __prop_ok = (validate_net_send(&json!({ "socket": socket, "data": oversized })).is_err()); prop_assert!(__prop_ok); };

        prop_assert_eq!(validate_ws_close(&json!({ "socket": socket })), Ok(socket));
        prop_assert_eq!(validate_net_close(&json!({ "socket": socket })), Ok(socket));
    }
}
