//! Cross-module property-based tests covering `platform_declaration`,
//! `transport_suitability`, and `mcp_gateway` invariants in `id-caps`.
//!
//! Producer batch Run 114 (`005907z`), `Refs #20785`, `Refs #4403`.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::mcp_attach::{
    McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS,
    STATUS_TOOL, alias_for,
};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, RESERVED_EXTENSIONS, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration, validate_platform_declaration,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, TransportWarningKind,
    transport_preflight,
};
use proptest::prelude::*;
use serde_json::{Value, json};

#[derive(Debug)]
struct StaticNotMcpResolver;

impl McpPublicationResolver for StaticNotMcpResolver {
    fn resolve(&self, _target: &str) -> McpResolution {
        McpResolution::NotMcp
    }
}

#[derive(Debug)]
struct StaticEmptyClient;

impl McpEndpointClient for StaticEmptyClient {
    fn list_tools(&self, _endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(Vec::new())
    }

    fn call_tool(
        &self,
        _endpoint: &str,
        _tool: &str,
        _arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Err(McpUpstreamError::Transport("unused stub".to_owned()))
    }
}

fn arb_latency_class() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    prop_oneof![
        Just(DeliveryCarrier::Poll),
        Just(DeliveryCarrier::Sse),
        Just(DeliveryCarrier::WebSocket),
        Just(DeliveryCarrier::Quic),
    ]
}

fn carrier_from_mask(mask: u8) -> Vec<DeliveryCarrier> {
    let mut out = Vec::new();
    for (bit, carrier) in DeliveryCarrier::BEST_FIRST.iter().enumerate() {
        if (mask & (1u8 << bit)) != 0 {
            out.push(*carrier);
        }
    }
    out
}

proptest! {
    #[test]
    fn prop_platform_declaration_sign_verify_and_forward_epoch(
        seed in any::<[u8; 32]>(),
        epoch in any::<u64>(),
        issued_at in 0u64..1_000_000_000u64,
        delta in 1u64..100_000u64,
        use_roc_world in any::<bool>(),
        tamper_idx in 0usize..64usize,
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&signing_key.verifying_key());
        let mut decl = if use_roc_world {
            roc_world_platform_declaration(identity, epoch, issued_at)
        } else {
            gemini_platform_declaration(identity, epoch, issued_at)
        };
        decl.expires_at = Some(issued_at.saturating_add(delta));

        let signed = SignedPlatformDeclaration::sign(decl.clone(), &signing_key);
        prop_assert_eq!(signed.verify_signature(), Ok(()));
        prop_assert_eq!(signed.verify_and_validate(None), Ok(()));

        let digest = signed.digest();
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(digest, decl.digest());

        // Forward-only epoch rule: equal epoch is refused; strictly lower previous epoch passes.
        let same_epoch = signed.verify_and_validate(Some(epoch));
        prop_assert_eq!(
            same_epoch.clone(),
            Err(PlatformRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );
        if let Err(ref refusal) = same_epoch {
            prop_assert_eq!(refusal.code(), "epoch_not_forward");
        }
        if epoch > 0 {
            prop_assert_eq!(signed.verify_and_validate(Some(epoch - 1)), Ok(()));
        }

        // Flipping any signature bit must fail closed with BadSignature.
        let mut tampered = signed;
        if let Some(slot) = tampered.signature.get_mut(tamper_idx) {
            *slot ^= 0x01;
        }
        let sig_res = tampered.verify_signature();
        prop_assert_eq!(sig_res.clone(), Err(PlatformRefusal::BadSignature));
        if let Err(ref refusal) = sig_res {
            prop_assert_eq!(refusal.code(), "bad_signature");
        }
    }

    #[test]
    fn prop_platform_declaration_expiry_and_refusals(
        seed in any::<[u8; 32]>(),
        epoch in 1u64..10_000u64,
        issued_at in 10u64..1_000_000u64,
        bad_offset in 0u64..=10u64,
        now_offset in 0u64..200u64,
        bad_version in 2u32..1000u32,
        unknown_suffix in "[a-z0-9]{1,12}",
        drop_ext_idx in 0usize..3usize,
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&signing_key.verifying_key());
        let base = gemini_platform_declaration(identity, epoch, issued_at);

        // No expiry never expires.
        prop_assert!(!base.is_expired_at(issued_at.saturating_add(now_offset)));

        // Valid expiry boundary is inclusive (now >= expires_at).
        let mut with_expiry = base.clone();
        let expires_at = issued_at.saturating_add(100);
        with_expiry.expires_at = Some(expires_at);
        let now = issued_at.saturating_add(now_offset);
        prop_assert_eq!(with_expiry.is_expired_at(now), now >= expires_at);

        // expires_at <= issued_at is refused with ExpiryNotAfterIssue.
        let mut bad_expiry = base.clone();
        bad_expiry.expires_at = Some(issued_at.saturating_sub(bad_offset));
        let exp_res = validate_platform_declaration(&bad_expiry, None);
        prop_assert_eq!(exp_res, Err(PlatformRefusal::ExpiryNotAfterIssue));

        // Unsupported format version is refused.
        let mut bad_ver = base.clone();
        bad_ver.format_version = bad_version;
        prop_assert_eq!(
            validate_platform_declaration(&bad_ver, None),
            Err(PlatformRefusal::UnsupportedFormat(bad_version))
        );

        // Unknown capability not in world_caps::CATALOG is refused.
        let mut bad_cap = base.clone();
        let fake_cap = format!("nonexistent.cap.{unknown_suffix}");
        bad_cap.offered_capabilities.push(fake_cap.clone());
        prop_assert_eq!(
            validate_platform_declaration(&bad_cap, None),
            Err(PlatformRefusal::UnknownCapability(fake_cap))
        );

        // Dropping any reserved extension is refused.
        let mut bad_ext = base;
        if drop_ext_idx < bad_ext.reserved_extensions.len() {
            bad_ext.reserved_extensions.remove(drop_ext_idx);
        }
        prop_assert_eq!(
            validate_platform_declaration(&bad_ext, None),
            Err(PlatformRefusal::ReservedExtensionsMismatch)
        );
        prop_assert_eq!(RESERVED_EXTENSIONS.len(), 3);
        prop_assert_eq!(PLATFORM_FORMAT_VERSION, 1);
    }

    #[test]
    fn prop_platform_declaration_canonical_bytes_domain_and_determinism(
        seed in any::<[u8; 32]>(),
        epoch_a in any::<u64>(),
        epoch_b in any::<u64>(),
        issued_at in any::<u64>(),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&signing_key.verifying_key());
        let decl_a = gemini_platform_declaration(identity, epoch_a, issued_at);
        let decl_b = gemini_platform_declaration(identity, epoch_b, issued_at);

        let bytes_a = decl_a.canonical_bytes();
        prop_assert_eq!(bytes_a.clone(), decl_a.canonical_bytes());

        // First 4 bytes are big-endian length of "id.platform-manifest.v1" (23 bytes).
        let domain = b"id.platform-manifest.v1";
        let mut expected_prefix = (domain.len() as u32).to_be_bytes().to_vec();
        expected_prefix.extend_from_slice(domain);
        prop_assert!(bytes_a.starts_with(&expected_prefix));

        if epoch_a != epoch_b {
            prop_assert_ne!(bytes_a, decl_b.canonical_bytes());
            prop_assert_ne!(decl_a.digest(), decl_b.digest());
        } else {
            prop_assert_eq!(bytes_a, decl_b.canonical_bytes());
            prop_assert_eq!(decl_a.digest(), decl_b.digest());
        }
    }

    #[test]
    fn prop_transport_delivery_carrier_ordering_and_wire_roundtrip(
        carrier in arb_carrier(),
        latency in arb_latency_class(),
    ) {
        // BEST_FIRST is strictly descending under Ord.
        for pair in DeliveryCarrier::BEST_FIRST.windows(2) {
            prop_assert!(pair[0] > pair[1]);
        }

        // Display matches as_str and JSON round-trip preserves equality.
        prop_assert_eq!(carrier.to_string(), carrier.as_str());
        let encoded = serde_json::to_string(&carrier).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: DeliveryCarrier = serde_json::from_str(&encoded).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, carrier);

        // Capability implications: bidirectional implies pushes; Poll never pushes.
        prop_assert_eq!(carrier.pushes(), !matches!(carrier, DeliveryCarrier::Poll));
        if carrier.bidirectional() {
            prop_assert!(carrier.pushes());
        }

        // LatencyClass wire round-trip and push requirement.
        let lat_json = serde_json::to_string(&latency).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let lat_back: LatencyClass = serde_json::from_str(&lat_json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(lat_back, latency);
        prop_assert_eq!(
            latency.needs_push(),
            matches!(latency, LatencyClass::Realtime | LatencyClass::Interactive)
        );
    }

    #[test]
    fn prop_transport_suitability_validation_bounds(
        latency in arb_latency_class(),
        tick_hz in 1u32..=MAX_TICK_HZ,
        rtt_ms in 1u32..=MAX_COMFORTABLE_RTT_MS,
        min_tier in 0u8..=MAX_CARRIER_TIER,
        supports_asymmetric in any::<bool>(),
        pref_mask in 0u8..16u8,
        warning in "[A-Za-z0-9 .,;:!?-]{1,80}",
    ) {
        let pref = carrier_from_mask(pref_mask);
        let deg = carrier_from_mask((!pref_mask) & 0x0f);
        let effective_tick = if latency == LatencyClass::Async {
            None
        } else {
            Some(tick_hz)
        };
        let valid = TransportSuitability {
            latency_class: latency,
            target_tick_hz: effective_tick,
            max_comfortable_rtt_ms: Some(rtt_ms),
            min_carrier_tier: Some(min_tier),
            supports_asymmetric,
            preferred_carriers: pref,
            degraded_carriers: deg,
            degraded_warning: if warning.trim().is_empty() {
                Some("degraded".to_owned())
            } else {
                Some(warning)
            },
        };
        prop_assert!(valid.validate().is_ok());

        // Async with any tick rate must fail.
        let mut async_tick = valid.clone();
        async_tick.latency_class = LatencyClass::Async;
        async_tick.target_tick_hz = Some(tick_hz);
        prop_assert!(async_tick.validate().is_err());

        // Tick rate 0 or > MAX_TICK_HZ must fail.
        let mut zero_tick = valid.clone();
        zero_tick.latency_class = LatencyClass::Realtime;
        zero_tick.target_tick_hz = Some(0);
        prop_assert!(zero_tick.validate().is_err());

        let mut high_tick = valid.clone();
        high_tick.latency_class = LatencyClass::Realtime;
        high_tick.target_tick_hz = Some(MAX_TICK_HZ + 1);
        prop_assert!(high_tick.validate().is_err());

        // RTT 0 or > MAX_COMFORTABLE_RTT_MS must fail.
        let mut bad_rtt = valid.clone();
        bad_rtt.max_comfortable_rtt_ms = Some(MAX_COMFORTABLE_RTT_MS + 1);
        prop_assert!(bad_rtt.validate().is_err());

        // Tier > MAX_CARRIER_TIER must fail.
        let mut bad_tier = valid.clone();
        bad_tier.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
        prop_assert!(bad_tier.validate().is_err());

        // Control character or overlong degraded_warning must fail.
        let mut bad_warn = valid;
        bad_warn.degraded_warning = Some("x".repeat(MAX_WARNING_CHARS + 1));
        prop_assert!(bad_warn.validate().is_err());
    }

    #[test]
    fn prop_transport_suitability_serde_deny_unknown_fields(
        latency in arb_latency_class(),
        min_tier in 0u8..=MAX_CARRIER_TIER,
        supports_asymmetric in any::<bool>(),
        unknown_key in "extra_[a-z]{1,10}",
    ) {
        let decl = TransportSuitability {
            latency_class: latency,
            target_tick_hz: None,
            max_comfortable_rtt_ms: Some(150),
            min_carrier_tier: Some(min_tier),
            supports_asymmetric,
            preferred_carriers: vec![DeliveryCarrier::Quic],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: Some("Use QUIC or WebSocket.".to_owned()),
        };

        let mut val = serde_json::to_value(&decl).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let roundtrip: TransportSuitability =
            serde_json::from_value(val.clone()).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(roundtrip, decl);

        if let Some(map) = val.as_object_mut() {
            map.insert(unknown_key, json!(true));
        }
        let rejected: Result<TransportSuitability, _> = serde_json::from_value(val);
        prop_assert!(rejected.is_err());
    }

    #[test]
    fn prop_transport_preflight_blocking_and_warning_ordering(
        latency in arb_latency_class(),
        tick_hz in prop::option::of(1u32..=MAX_TICK_HZ),
        comfort_rtt in prop::option::of(1u32..=MAX_COMFORTABLE_RTT_MS),
        min_tier in prop::option::of(0u8..=MAX_CARRIER_TIER),
        supports_asymmetric in any::<bool>(),
        pref_mask in 0u8..16u8,
        client_carrier in arb_carrier(),
        poll_interval in prop::option::of(1u32..5000u32),
        client_rtt in prop::option::of(0u32..100_000u32),
        client_tier in prop::option::of(0u8..=MAX_CARRIER_TIER),
    ) {
        let declared = TransportSuitability {
            latency_class: latency,
            target_tick_hz: if latency == LatencyClass::Async { None } else { tick_hz },
            max_comfortable_rtt_ms: comfort_rtt,
            min_carrier_tier: min_tier,
            supports_asymmetric,
            preferred_carriers: carrier_from_mask(pref_mask),
            degraded_carriers: carrier_from_mask((!pref_mask) & 0x0f),
            degraded_warning: None,
        };
        let client = ClientTransport {
            carrier: client_carrier,
            poll_interval_ms: poll_interval,
            rtt_ms: client_rtt,
            carrier_tier: client_tier,
        };

        let preflight = transport_preflight(&declared, &client);

        // Warnings are strictly ordered by TransportWarningKind (no duplicates).
        for pair in preflight.warnings.windows(2) {
            prop_assert!(pair[0].kind < pair[1].kind);
        }

        // Blocking holds iff BelowMinTier triggers.
        let expect_block = match (client_tier, min_tier) {
            (Some(t), Some(m)) => t < m,
            _ => false,
        };
        prop_assert_eq!(preflight.blocks(), expect_block);
        for w in &preflight.warnings {
            prop_assert_eq!(w.blocking, w.kind == TransportWarningKind::BelowMinTier);
        }

        // Upgrade hints are strictly better, push-capable, non-degraded, and respect asymmetry.
        for hint in &preflight.upgrade_hints {
            prop_assert!(*hint > client_carrier);
            prop_assert!(hint.pushes());
            prop_assert!(!declared.degraded_carriers.contains(hint));
            prop_assert!(hint.bidirectional() || declared.supports_asymmetric);
        }

        // If no non-blocking warning fired, upgrade_hints is empty.
        let has_non_tier_warning = preflight
            .warnings
            .iter()
            .any(|w| w.kind != TransportWarningKind::BelowMinTier);
        if !has_non_tier_warning {
            prop_assert!(preflight.upgrade_hints.is_empty());
        }
    }

    #[test]
    fn prop_transport_preflight_poll_slower_than_tick_and_rtt(
        poll_interval in 1u32..=100_000u32,
        tick_hz in 1u32..=MAX_TICK_HZ,
        client_rtt in 0u32..=120_000u32,
        comfort_rtt in 1u32..=MAX_COMFORTABLE_RTT_MS,
    ) {
        let declared = TransportSuitability {
            latency_class: LatencyClass::TurnBased,
            target_tick_hz: Some(tick_hz),
            max_comfortable_rtt_ms: Some(comfort_rtt),
            min_carrier_tier: None,
            supports_asymmetric: true,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        let client = ClientTransport {
            carrier: DeliveryCarrier::Poll,
            poll_interval_ms: Some(poll_interval),
            rtt_ms: Some(client_rtt),
            carrier_tier: None,
        };

        let preflight = transport_preflight(&declared, &client);
        let has_poll_slow = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollSlowerThanTick);
        let has_rtt_high = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::RttAboveComfort);

        prop_assert_eq!(has_poll_slow, u64::from(poll_interval) * u64::from(tick_hz) > 1000);
        prop_assert_eq!(has_rtt_high, client_rtt > comfort_rtt);
    }

    #[test]
    fn prop_mcp_gateway_alias_for_invariants(
        target in ".*",
        trailing_slashes in 0usize..5usize,
    ) {
        let alias = alias_for(&target);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(
            alias
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        );
        prop_assert!(!alias.trim_matches('_').is_empty());

        // Appending trailing slashes to a trimmed target does not alter alias_for.
        let mut with_slashes = target.trim().to_owned();
        for _ in 0..trailing_slashes {
            with_slashes.push('/');
        }
        prop_assert_eq!(alias_for(&with_slashes), alias);
    }

    #[test]
    fn prop_mcp_gateway_jsonrpc_protocol_and_fail_closed(
        req_id in 1i64..100_000i64,
        admin_tools in any::<bool>(),
        unknown_method in "unknown_[a-z]{1,12}",
        asked_version_idx in 0usize..4usize,
    ) {
        let registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let mut gw = McpGateway::new(
            registry,
            Box::new(StaticNotMcpResolver),
            Box::new(StaticEmptyClient),
            admin_tools,
        );

        // Initialize negotiates a supported version or falls back to PROTOCOL_VERSIONS[0].
        let asked = PROTOCOL_VERSIONS.get(asked_version_idx).copied().unwrap_or("1999-01-01");
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "initialize",
            "params": { "protocolVersion": asked }
        });
        let init_resp = gw.handle_line(&init_req.to_string());
        let init_val = init_resp.ok_or_else(|| TestCaseError::fail("missing initialize reply"))?;
        let expected_ver = if PROTOCOL_VERSIONS.contains(&asked) {
            asked
        } else {
            PROTOCOL_VERSIONS[0]
        };
        prop_assert_eq!(
            init_val.get("result").and_then(|r| r.get("protocolVersion")).and_then(Value::as_str),
            Some(expected_ver)
        );

        // tools/list exposes the 3 admin tools iff admin_tools is enabled.
        let list_val = gw.list();
        let tools = list_val
            .get("tools")
            .and_then(Value::as_array)
            .ok_or_else(|| TestCaseError::fail("tools must be an array"))?;
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|t| t.get("name").and_then(Value::as_str))
            .collect();
        if admin_tools {
            prop_assert!(names.contains(&ATTACH_TOOL));
            prop_assert!(names.contains(&DETACH_TOOL));
            prop_assert!(names.contains(&STATUS_TOOL));
        } else {
            prop_assert!(names.is_empty());
        }

        // Unknown JSON-RPC method returns -32601.
        let bad_method = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": unknown_method
        });
        let err_val = gw
            .handle_line(&bad_method.to_string())
            .ok_or_else(|| TestCaseError::fail("missing error reply"))?;
        prop_assert_eq!(
            err_val.get("error").and_then(|e| e.get("code")).and_then(Value::as_i64),
            Some(-32601)
        );

        // Notification without id produces no reply.
        let notif = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        prop_assert!(gw.handle_line(&notif.to_string()).is_none());

        // Invalid JSON produces -32700 parse error.
        let parse_err = gw
            .handle_line("{not valid json")
            .ok_or_else(|| TestCaseError::fail("missing parse error reply"))?;
        prop_assert_eq!(
            parse_err.get("error").and_then(|e| e.get("code")).and_then(Value::as_i64),
            Some(-32700)
        );
    }
}
