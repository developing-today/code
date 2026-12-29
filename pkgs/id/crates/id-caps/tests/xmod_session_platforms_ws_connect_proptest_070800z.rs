//! Cross-module property-based tests for `session_synth::platforms` and
//! `ws_connect` (`Refs #4403`, `Refs #25105`).
//!
//! Verifies built-in surface alias symmetry, identity determinism, core
//! conformance across all 6 built-in surfaces, WebSocket / raw-socket request
//! validation, allowlist port-pinning invariants, and strict purity of
//! `Gemini`, `Gopher`, and `WebHtml` surfaces with respect to outbound sockets.

use std::collections::BTreeSet;

use id_caps::session_synth::platforms::{
    BuiltinSurface, all_builtin_surface_declarations, default_surface_identity,
    platform_aliases_match, verify_all_builtin_surfaces_conformance,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_SEND_BYTES,
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS,
    MIN_WS_IDLE_TIMEOUT_MS, NetProtocol, WS_CONNECT_CAP, WsPayload, check_negotiated_protocol,
    net_entry_admits, validate_net_close, validate_net_connect, validate_net_send,
    validate_ws_close, validate_ws_connect, validate_ws_send, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;
use serde_json::json;

fn valid_domain() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,10}\\.[a-z]{2,5}".prop_map(|s| s)
}

fn valid_protocol_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}".prop_map(|s| s)
}

proptest! {
    #[test]
    fn builtin_surfaces_aliases_identities_and_conformance_hold(
        epoch in 1u64..10_000u64,
        issued_at in 1u64..2_000_000_000u64,
    ) {
        let mut identities = BTreeSet::new();
        for surface in BuiltinSurface::ALL {
            let canon = surface.canonical_name();
            let alias = surface.app_manifest_alias();

            prop_assert_eq!(BuiltinSurface::parse(canon), Some(surface));
            prop_assert_eq!(BuiltinSurface::parse(alias), Some(surface));

            // Alias matching is reflexive and symmetric.
            prop_assert!(platform_aliases_match(canon, canon));
            prop_assert!(platform_aliases_match(alias, alias));
            prop_assert!(platform_aliases_match(canon, alias));
            prop_assert!(platform_aliases_match(alias, canon));

            // Deterministic and unique default identities across all 6 surfaces.
            let id1 = default_surface_identity(surface);
            let id2 = default_surface_identity(surface);
            prop_assert_eq!(id1, id2);
            identities.insert(id1.0);
        }
        prop_assert_eq!(identities.len(), BuiltinSurface::ALL.len());

        // Distinct CLI transport aliases must never conflate with each other.
        prop_assert!(platform_aliases_match("cli_terminal", "roc-ssh"));
        prop_assert!(platform_aliases_match("cli_terminal", "roc-telnet"));
        prop_assert!(!platform_aliases_match("roc-ssh", "roc-telnet"));
        prop_assert!(!platform_aliases_match("roc-telnet", "roc-ssh"));

        let shared_id = default_surface_identity(BuiltinSurface::WorldSession);
        let decls = all_builtin_surface_declarations(shared_id, epoch, issued_at);
        prop_assert_eq!(decls.len(), BuiltinSurface::ALL.len());

        let reports = verify_all_builtin_surfaces_conformance(
            shared_id,
            epoch,
            issued_at,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());
        for report in &reports {
            prop_assert_eq!(report.failed, 0);
            prop_assert_eq!(report.passed, report.total);
            prop_assert!(report.total > 0);
        }

        // Pure presentation surfaces must never offer outbound network/socket caps.
        for pure in [
            BuiltinSurface::WebHtml,
            BuiltinSurface::Gemini,
            BuiltinSurface::Gopher,
        ] {
            let decl = pure.declaration(shared_id, epoch, issued_at);
            prop_assert!(!decl.offered_capabilities.iter().any(|c| c == WS_CONNECT_CAP));
            prop_assert!(!decl.offered_capabilities.iter().any(|c| c == "net.connect"));
            prop_assert!(!decl.offered_capabilities.iter().any(|c| c == "http.fetch"));
        }
    }

    #[test]
    fn ws_connect_validates_urls_protocols_bounds_and_allowlist(
        host in valid_domain(),
        use_wss in any::<bool>(),
        raw_protos in prop::collection::btree_set(valid_protocol_token(), 0..=MAX_WS_CONNECT_PROTOCOLS),
        msg_cap in 1u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
    ) {
        let scheme = if use_wss { "wss" } else { "ws" };
        let url = format!("{scheme}://{host}/socket");
        let protos: Vec<String> = raw_protos.into_iter().collect();

        prop_assert_eq!(validate_ws_url(&url), Some(host.clone()));
        prop_assert!(ws_entry_admits(&host, &url));
        prop_assert!(!ws_entry_admits("other.invalid", &url));

        // Non-ws scheme, credentials, and fragments are rejected.
        prop_assert!(validate_ws_url(&format!("https://{host}/socket")).is_none(), "expected condition to hold");
        prop_assert!(validate_ws_url(&format!("{scheme}://user:pass@{host}/socket")).is_none(), "expected condition to hold");
        prop_assert!(validate_ws_url(&format!("{scheme}://{host}/socket#frag")).is_none(), "expected condition to hold");

        // Full valid request succeeds.
        let req = json!({
            "url": url,
            "protocols": protos,
            "max_message_bytes": msg_cap,
            "idle_timeout_ms": idle_ms,
        });
        let parsed = validate_ws_connect(&req);
        prop_assert!(parsed.is_ok());
        if let Ok(conn) = parsed {
            prop_assert_eq!(conn.host, host);
            prop_assert_eq!(conn.max_message_bytes, msg_cap);
            prop_assert_eq!(conn.idle_timeout_ms, idle_ms);
            prop_assert_eq!(conn.protocols.len(), protos.len());
        }

        // Omitted optional bounds fall back to documented defaults.
        let minimal = validate_ws_connect(&json!({ "url": url }));
        prop_assert!(minimal.is_ok());
        if let Ok(conn) = minimal {
            prop_assert_eq!(conn.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
            prop_assert_eq!(conn.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);
        }

        // Out-of-range message cap and idle timeout fail closed.
        prop_assert!(validate_ws_connect(&json!({ "url": url, "max_message_bytes": 0 })).is_err(), "expected condition to hold");
        prop_assert!(validate_ws_connect(&json!({
            "url": url,
            "max_message_bytes": MAX_WS_CLIENT_MESSAGE_BYTES + 1
        })).is_err(), "expected condition to hold");
        prop_assert!(validate_ws_connect(&json!({
            "url": url,
            "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1
        })).is_err(), "expected condition to hold");
        prop_assert!(validate_ws_connect(&json!({
            "url": url,
            "idle_timeout_ms": MAX_WS_IDLE_TIMEOUT_MS + 1
        })).is_err(), "expected condition to hold");
    }

    #[test]
    fn negotiated_protocol_and_send_close_validators_are_strict(
        offered in prop::collection::vec(valid_protocol_token(), 0..=4),
        unoffered_suffix in "[a-z]{2,8}",
        socket_id in any::<u64>(),
        text_len in 0usize..256usize,
        use_text in any::<bool>(),
    ) {
        // Server choosing None is always accepted.
        prop_assert_eq!(check_negotiated_protocol(&offered, None), Ok(None));

        // Every offered protocol is accepted when chosen.
        for proto in &offered {
            prop_assert_eq!(
                check_negotiated_protocol(&offered, Some(proto.as_str())),
                Ok(Some(proto.clone()))
            );
        }

        // A protocol never offered is rejected.
        let alien = format!("unoffered-{unoffered_suffix}");
        if !offered.iter().any(|p| p == &alien) {
            prop_assert!(check_negotiated_protocol(&offered, Some(&alien)).is_err());
        }

        // ws.send requires strictly one of text or data.
        let payload_str = "a".repeat(text_len);
        let ws_ok = if use_text {
            validate_ws_send(&json!({ "socket": socket_id, "text": payload_str }))
        } else {
            validate_ws_send(&json!({ "socket": socket_id, "data": payload_str }))
        };
        prop_assert!(ws_ok.is_ok());
        if let Ok(sent) = ws_ok {
            prop_assert_eq!(sent.socket, socket_id);
            if use_text {
                prop_assert!(matches!(sent.payload, WsPayload::Text(_)));
            } else {
                prop_assert!(matches!(sent.payload, WsPayload::Base64(_)));
            }
        }
        prop_assert!(validate_ws_send(&json!({ "socket": socket_id })).is_err(), "expected condition to hold");
        prop_assert!(validate_ws_send(&json!({
            "socket": socket_id,
            "text": "hi",
            "data": "aGk="
        })).is_err(), "expected condition to hold");

        // net.send enforces MAX_NET_SEND_BYTES; close round-trips socket_id.
        let net_ok = validate_net_send(&json!({ "socket": socket_id, "data": "aGk=" }));
        prop_assert_eq!(net_ok, Ok((socket_id, "aGk=".to_owned())));
        let oversized_b64 = "A".repeat((MAX_NET_SEND_BYTES / 3 + 2) * 4);
        prop_assert!(validate_net_send(&json!({
            "socket": socket_id,
            "data": oversized_b64
        })).is_err(), "expected condition to hold");

        prop_assert_eq!(validate_ws_close(&json!({ "socket": socket_id })), Ok(socket_id));
        prop_assert_eq!(validate_net_close(&json!({ "socket": socket_id })), Ok(socket_id));
    }

    #[test]
    fn net_connect_requires_explicit_port_on_allowlist(
        host in valid_domain(),
        port in 1u16..=65535u16,
        other_port in 1u16..=65535u16,
        proto_choice in 0u8..3u8,
    ) {
        let req = match proto_choice {
            0 => json!({ "host": host, "port": u32::from(port) }),
            1 => json!({ "host": host, "port": u32::from(port), "protocol": "tls" }),
            _ => json!({ "host": host, "port": u32::from(port), "protocol": "tcp" }),
        };
        let parsed = validate_net_connect(&req);
        prop_assert!(parsed.is_ok());
        let Ok(target) = parsed else { return Ok(()); };
        prop_assert_eq!(target.port, port);
        prop_assert_eq!(
            target.protocol,
            if proto_choice == 2 { NetProtocol::Tcp } else { NetProtocol::Tls }
        );

        let exact_entry = format!("{host}:{port}");
        prop_assert!(net_entry_admits(&exact_entry, &target));
        // Bare host without port must NEVER admit raw net.connect.
        prop_assert!(!net_entry_admits(&host, &target));
        if other_port != port {
            prop_assert!(!net_entry_admits(&format!("{host}:{other_port}"), &target), "expected condition to hold");
        }

        // Port 0 and invalid protocol are rejected.
        prop_assert!(validate_net_connect(&json!({ "host": host, "port": 0 })).is_err(), "expected condition to hold");
        prop_assert!(validate_net_connect(&json!({
            "host": host,
            "port": u32::from(port),
            "protocol": "udp"
        })).is_err(), "expected condition to hold");
    }
}
