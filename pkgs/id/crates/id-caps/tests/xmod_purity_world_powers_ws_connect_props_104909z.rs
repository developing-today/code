//! Property-based tests covering `id_caps::world_caps::purity`,
//! `id_caps::world_powers`, and `id_caps::ws_connect` invariants and
//! cross-module composition.

use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_caps::{ImpurityKind, PurityClass, PurityLevel};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_SEND_BYTES,
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_IDLE_TIMEOUT_MS, MIN_WS_IDLE_TIMEOUT_MS, NET_CLOSE_CAP,
    NET_SEND_CAP, NetProtocol, WS_CLOSE_CAP, WS_CONNECT_CAP, WS_SEND_CAP, WsPayload,
    check_negotiated_protocol, net_entry_admits, validate_net_close, validate_net_connect,
    validate_net_send, validate_ws_close, validate_ws_connect, validate_ws_send, validate_ws_url,
    ws_entry_admits,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn arb_valid_powers() -> impl Strategy<Value = WorldPowers> {
    (0_u16..=WorldPowers::all_recognized().bits())
        .prop_filter_map("valid recognized bits", WorldPowers::from_bits)
}

proptest! {
    #[test]
    fn purity_level_lattice_axioms_and_wire_roundtrip(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
    ) {
        // Semilattice laws: commutativity, associativity, idempotence.
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));
        prop_assert_eq!(a.join(a), a);

        // Identity (L1Pure) and absorbing top (UnscopedImpure).
        prop_assert_eq!(a.join(PurityLevel::L1Pure), a);
        prop_assert_eq!(a.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);

        // Ordinal monotonicity matches Ord.
        prop_assert_eq!(a.ordinal() <= b.ordinal(), a <= b);

        // Wire name bijection and legacy "impure" alias.
        prop_assert_eq!(PurityLevel::from_wire_name(a.wire_name()), Some(a));
        prop_assert_eq!(PurityLevel::from_wire_name("impure"), Some(PurityLevel::UnscopedImpure));
        prop_assert_eq!(a.is_certified(), a != PurityLevel::UnscopedImpure);
        prop_assert_eq!(a.to_legacy_class().is_pure(), a == PurityLevel::L1Pure);
    }

    #[test]
    fn purity_registry_fail_closed_and_known_providers(
        suffix in "[a-z0-9_]{3,16}",
    ) {
        let unknown = format!("unregistered.{suffix}");
        prop_assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(&unknown),
            PurityClass::Impure(ImpurityKind::Unknown)
        );
        prop_assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(&unknown),
            PurityLevel::UnscopedImpure
        );

        // Wildcard and dynamic markers must always fail closed.
        for marker in ["*", "<unknown>", "RegistryProbe"] {
            prop_assert_eq!(
                PROVIDER_REGISTRY.purity_for_name(marker),
                PurityClass::Impure(ImpurityKind::Unknown)
            );
            prop_assert_eq!(
                PROVIDER_REGISTRY.min_purity_level_for_name(marker),
                PurityLevel::UnscopedImpure
            );
        }

        // Known pure and impure providers preserve expected classes.
        prop_assert_eq!(PROVIDER_REGISTRY.purity_for_name("RocJson"), PurityClass::Pure);
        prop_assert_eq!(PROVIDER_REGISTRY.min_purity_level_for_name("RocJson"), PurityLevel::L1Pure);
        prop_assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name("http.fetch"),
            PurityLevel::L5FetchImpure
        );
        prop_assert_eq!(
            PROVIDER_REGISTRY.purity_for_name(WS_CONNECT_CAP),
            PurityClass::Impure(ImpurityKind::ExternalIo)
        );
        prop_assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(WS_CONNECT_CAP),
            PurityLevel::UnscopedImpure
        );
    }

    #[test]
    fn world_powers_bit_validation_and_boolean_algebra(
        raw in any::<u16>(),
        a in arb_valid_powers(),
        b in arb_valid_powers(),
    ) {
        let all_bits = WorldPowers::all_recognized().bits();
        prop_assert_eq!(WorldPowers::from_bits(raw).is_some(), raw <= all_bits);

        let inter = a.intersect(b);
        let uni = a.union(b);
        let diff = a.difference(b);

        prop_assert!(a.contains(inter));
        prop_assert!(b.contains(inter));
        prop_assert!(uni.contains(a));
        prop_assert!(uni.contains(b));
        prop_assert!(diff.intersect(b).is_empty());
        prop_assert_eq!(diff.union(inter), a);

        // Wire name round-trip preserves exact bitset.
        let names: Vec<&str> = a.names().collect();
        prop_assert_eq!(names.len(), usize::try_from(a.count()).unwrap_or(0));
        prop_assert_eq!(WorldPowers::from_names(names), Some(a));
        prop_assert_eq!(WorldPowers::from_name("not_a_real_power"), None);
    }

    #[test]
    fn world_powers_implied_by_scopes_and_muted_tag_guard(
        tag in "[a-z0-9_-]{1,20}",
        granted in arb_valid_powers(),
    ) {
        let builder_powers = WorldPowers::implied_by(WorldScopes::BUILDER);
        prop_assert_eq!(builder_powers, WorldPowers::INSTALL);

        let mod_powers = WorldPowers::implied_by(WorldScopes::MODERATOR);
        prop_assert_eq!(
            mod_powers,
            WorldPowers::REVOKE.union(WorldPowers::BOOT).union(WorldPowers::MUTE)
        );

        prop_assert!(WorldPowers::implied_by(WorldScopes::GUEST).is_empty());

        let effective = WorldPowers::effective(WorldScopes::MODERATOR, granted);
        prop_assert!(effective.contains(mod_powers));
        prop_assert!(effective.contains(granted));

        prop_assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
        if tag != MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::TAG);
        }
    }

    #[test]
    fn ws_connect_url_validation_and_bounds(
        path_seg in "[a-z0-9_-]{1,16}",
        max_msg in 1_u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
        use_wss in any::<bool>(),
    ) {
        let scheme = if use_wss { "wss" } else { "ws" };
        let url = format!("{scheme}://API.Example.COM/{path_seg}");
        let validated_url = validate_ws_url(&url);
        prop_assert_eq!(validated_url.as_deref(), Some("api.example.com"));

        let args = json!({
            "url": url,
            "protocols": ["chat.v1"],
            "max_message_bytes": max_msg,
            "idle_timeout_ms": idle_ms,
        });
        let validated = validate_ws_connect(&args);
        prop_assert!(validated.is_ok());
        if let Ok(conn) = validated {
            prop_assert_eq!(conn.host.as_str(), "api.example.com");
            prop_assert_eq!(conn.max_message_bytes, max_msg);
            prop_assert_eq!(conn.idle_timeout_ms, idle_ms);
            prop_assert_eq!(conn.protocols, vec![String::from("chat.v1")]);
        }

        // Defaults apply when optional bounds are omitted.
        let defaults_only = validate_ws_connect(&json!({ "url": "wss://api.example.com/ws" }));
        prop_assert!(defaults_only.is_ok());
        if let Ok(conn) = defaults_only {
            prop_assert_eq!(conn.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
            prop_assert_eq!(conn.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);
        }

        // Refused URLs: credentials, fragments, wrong scheme.
        prop_assert!(validate_ws_url("wss://user:pass@api.example.com/ws").is_none());
        prop_assert!(validate_ws_url("wss://api.example.com/ws#frag").is_none());
        prop_assert!(validate_ws_url("https://api.example.com/ws").is_none());

        // Refused bounds: zero message cap, too-short idle timeout, duplicate protocol.
        prop_assert!(validate_ws_connect(&json!({
            "url": "wss://api.example.com/ws",
            "max_message_bytes": 0,
        })).is_err(), "expected condition to hold");
        prop_assert!(validate_ws_connect(&json!({
            "url": "wss://api.example.com/ws",
            "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1,
        })).is_err(), "expected condition to hold");
        prop_assert!(validate_ws_connect(&json!({
            "url": "wss://api.example.com/ws",
            "protocols": ["dup", "dup"],
        })).is_err(), "expected condition to hold");
    }

    #[test]
    fn ws_connect_entry_admits_and_protocol_negotiation(
        proto_a in "[a-z][a-z0-9._-]{1,12}",
        proto_b in "[a-z][a-z0-9._-]{1,12}",
        port in 1025_u16..65000,
    ) {
        prop_assert!(ws_entry_admits("api.example.com", "wss://api.example.com/live"));
        prop_assert!(!ws_entry_admits("api.example.com", &format!("wss://api.example.com:{port}/live")), "expected condition to hold");
        prop_assert!(ws_entry_admits(
            &format!("api.example.com:{port}"),
            &format!("wss://api.example.com:{port}/live"),
        ), "expected condition to hold");

        let offered = vec![proto_a.clone()];
        prop_assert_eq!(check_negotiated_protocol(&offered, None), Ok(None));
        prop_assert_eq!(
            check_negotiated_protocol(&offered, Some(&proto_a)),
            Ok(Some(proto_a.clone()))
        );
        if proto_b != proto_a {
            prop_assert!(check_negotiated_protocol(&offered, Some(&proto_b)).is_err());
        }
    }

    #[test]
    fn net_connect_validation_and_explicit_port_allowlist(
        label in "[a-z][a-z0-9]{1,10}",
        port in 1_u16..=65535,
        use_tcp in any::<bool>(),
    ) {
        let host = format!("{label}.example.com");
        let proto_str = if use_tcp { "tcp" } else { "tls" };
        let res = validate_net_connect(&json!({
            "host": host,
            "port": u32::from(port),
            "protocol": proto_str,
        }));
        prop_assert!(res.is_ok());
        if let Ok(target) = res {
            let expected_proto = if use_tcp { NetProtocol::Tcp } else { NetProtocol::Tls };
            prop_assert_eq!(target.protocol, expected_proto);
            prop_assert_eq!(target.port, port);
            prop_assert!(net_entry_admits(&format!("{host}:{port}"), &target), "expected condition to hold");
            // Bare host entry without port must never admit a raw net.connect socket.
            prop_assert!(!net_entry_admits(&host, &target));
        }

        // Port 0, out-of-u16 port, and unknown transport must be refused.
        prop_assert!(validate_net_connect(&json!({ "host": host, "port": 0 })).is_err(), "expected condition to hold");
        prop_assert!(validate_net_connect(&json!({ "host": host, "port": 70000 })).is_err(), "expected condition to hold");
        prop_assert!(validate_net_connect(&json!({
            "host": host,
            "port": u32::from(port),
            "protocol": "udp",
        })).is_err(), "expected condition to hold");
    }

    #[test]
    fn ws_send_and_net_send_payload_guards(
        socket in any::<u64>(),
        text in "[a-z0-9 ]{0,64}",
        b64_quads in 0_usize..32,
    ) {
        let ok_text = validate_ws_send(&json!({ "socket": socket, "text": text }));
        prop_assert!(ok_text.is_ok());
        if let Ok(send) = ok_text {
            prop_assert_eq!(send.socket, socket);
            prop_assert_eq!(send.payload, WsPayload::Text(text.clone()));
        }

        let b64 = "AAAA".repeat(b64_quads);
        let ok_bin = validate_ws_send(&json!({ "socket": socket, "data": b64 }));
        prop_assert!(ok_bin.is_ok());
        if let Ok(send) = ok_bin {
            prop_assert_eq!(send.payload, WsPayload::Base64(b64.clone()));
        }

        // Both text and data, or neither, must be rejected.
        prop_assert!(validate_ws_send(&json!({
            "socket": socket,
            "text": text,
            "data": b64,
        })).is_err(), "expected condition to hold");
        prop_assert!(validate_ws_send(&json!({ "socket": socket })).is_err(), "expected condition to hold");

        // net.send accepts bounded base64 and rejects oversized payloads.
        prop_assert_eq!(
            validate_net_send(&json!({ "socket": socket, "data": b64 })),
            Ok((socket, b64))
        );
        let oversized_quads = (MAX_NET_SEND_BYTES / 3) + 4;
        let oversized = "AAAA".repeat(oversized_quads);
        prop_assert!(validate_net_send(&json!({ "socket": socket, "data": oversized })).is_err(), "expected condition to hold");

        prop_assert_eq!(validate_ws_close(&json!({ "socket": socket })), Ok(socket));
        prop_assert_eq!(validate_net_close(&json!({ "socket": socket })), Ok(socket));
    }

    #[test]
    fn cross_module_purity_powers_ws_connect_bridge(
        ceiling in arb_valid_powers(),
        port in 1025_u16..65000,
    ) {
        // Outbound socket capabilities are all registered as ExternalIo / UnscopedImpure.
        for cap in [WS_CONNECT_CAP, WS_SEND_CAP, WS_CLOSE_CAP, NET_SEND_CAP, NET_CLOSE_CAP] {
            prop_assert_eq!(
                PROVIDER_REGISTRY.purity_for_name(cap),
                PurityClass::Impure(ImpurityKind::ExternalIo)
            );
            prop_assert_eq!(
                PROVIDER_REGISTRY.min_purity_level_for_name(cap),
                PurityLevel::UnscopedImpure
            );
        }

        let net_target = validate_net_connect(&json!({
            "host": "relay.example.com",
            "port": u32::from(port),
            "protocol": "tls",
        }));
        prop_assert!(net_target.is_ok());
        if let Ok(target) = net_target {
            prop_assert!(net_entry_admits(&format!("relay.example.com:{port}"), &target), "expected condition to hold");
        }

        let requested = WorldPowers::EDIT_LOCKS.union(WorldPowers::SEE_LOCKS);
        let attenuated = requested.intersect(ceiling);
        prop_assert!(ceiling.contains(attenuated));
        prop_assert!(requested.contains(attenuated));
    }
}
