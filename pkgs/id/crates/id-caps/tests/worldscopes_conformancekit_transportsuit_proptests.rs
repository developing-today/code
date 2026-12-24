//! Property-based tests for `world_scopes`, `conformance_kit`, and `transport_suitability`.

use ed25519_dalek::SigningKey;
use id_caps::conformance_kit::run_core_conformance_kit;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, TransportSuitability, transport_preflight,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn world_scopes_lattice_and_attenuation_invariants(
        a_raw in 0_u8..=0x7f,
        b_raw in 0_u8..=0x7f,
    ) {
        let a = WorldScopes::from_bits(a_raw);
        let b = WorldScopes::from_bits(b_raw);
        prop_assert!(a.is_some() && b.is_some());
        if let (Some(sa), Some(sb)) = (a, b) {
            prop_assert_eq!(sa.bits(), a_raw);
            prop_assert_eq!(sa.union(sb), sb.union(sa));
            prop_assert_eq!(sa.intersect(sb), sb.intersect(sa));
            prop_assert_eq!(sa.union(sa), sa);
            prop_assert_eq!(sa.intersect(sa), sa);
            prop_assert!(sa.union(sb).contains(sa));
            prop_assert!(sa.contains(sa.intersect(sb)));
            // Current contract: attenuation is delegation-only — the
            // holder must carry DELEGATE, the request must carry JOIN,
            // and the holder's implied set must cover the request.
            prop_assert_eq!(
                sa.attenuate(sb).is_some(),
                sa.contains(WorldScopes::DELEGATE)
                    && sb.contains(WorldScopes::JOIN)
                    && sa.implied().contains(sb)
            );
            if let Some(att) = sa.attenuate(sb) {
                prop_assert_eq!(att, sb);
            }
        }
        // High bit (0x80) is unrecognized and rejected
        prop_assert_eq!(WorldScopes::from_bits(a_raw | 0x80), None);
    }

    #[test]
    fn conformance_kit_passes_for_any_valid_roc_world_platform_key(
        key_byte in 1_u8..=250,
        epoch in 1_u64..=1_000,
    ) {
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let decl = roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            1_700_000_000,
        );
        let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        prop_assert!(report.all_passed());
        prop_assert_eq!(report.failed, 0);
        prop_assert_eq!(report.passed, report.total);
    }

    #[test]
    fn transport_suitability_validates_bounds_and_blocks_below_tier(
        tick_hz in 1_u32..=MAX_TICK_HZ,
        max_rtt in 1_u32..=MAX_COMFORTABLE_RTT_MS,
        min_tier in 1_u8..=MAX_CARRIER_TIER,
        client_tier in 0_u8..=MAX_CARRIER_TIER,
    ) {
        let decl = TransportSuitability {
            latency_class: LatencyClass::Interactive,
            target_tick_hz: Some(tick_hz),
            max_comfortable_rtt_ms: Some(max_rtt),
            min_carrier_tier: Some(min_tier),
            supports_asymmetric: false,
            preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: Some("Polling degrades responsiveness.".to_owned()),
        };
        prop_assert!(decl.validate().is_ok());

        let client = ClientTransport {
            carrier: DeliveryCarrier::WebSocket,
            poll_interval_ms: None,
            rtt_ms: Some(max_rtt / 2),
            carrier_tier: Some(client_tier),
        };
        let preflight = transport_preflight(&decl, &client);
        prop_assert_eq!(preflight.blocks(), client_tier < min_tier);

        // Out-of-range tier fails validation
        let mut bad = decl;
        bad.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
        prop_assert!(bad.validate().is_err());
    }
}
