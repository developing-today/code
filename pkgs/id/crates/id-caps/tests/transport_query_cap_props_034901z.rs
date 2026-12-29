//! Property-based tests for `id_caps::transport_suitability` and `id_caps::query_cap_terms`.
//!
//! Covers `TransportSuitability` validation bounds, serde round-trip, pure
//! `transport_preflight` warning/blocking invariants, `ReadMode::covers`, and
//! `freshness_narrows` partial-order properties.

use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, TransportSuitability, TransportWarningKind, transport_preflight,
};
use id_caps::query_cap_terms::{ReadMode, freshness_narrows};
use id_core::graph::read_freshness::FreshnessContract;
use proptest::prelude::*;

fn latency_strat() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

fn carrier_strat() -> impl Strategy<Value = DeliveryCarrier> {
    prop_oneof![
        Just(DeliveryCarrier::Poll),
        Just(DeliveryCarrier::Sse),
        Just(DeliveryCarrier::WebSocket),
        Just(DeliveryCarrier::Quic),
    ]
}

fn freshness_strat() -> impl Strategy<Value = FreshnessContract> {
    prop_oneof![
        Just(FreshnessContract::ServeAndName),
        (0u64..120_000).prop_map(|max_age_ms| FreshnessContract::RequireFreshProof { max_age_ms }),
    ]
}

fn read_mode_strat() -> impl Strategy<Value = ReadMode> {
    prop_oneof![Just(ReadMode::OneShot), Just(ReadMode::Live)]
}

proptest! {
    #[test]
    fn prop_transport_suitability_valid_serde_and_preflight_invariants(
        latency_class in latency_strat(),
        target_tick_hz in proptest::option::of(1u32..=MAX_TICK_HZ),
        max_comfortable_rtt_ms in proptest::option::of(1u32..=MAX_COMFORTABLE_RTT_MS),
        min_carrier_tier in proptest::option::of(0u8..=MAX_CARRIER_TIER),
        supports_asymmetric in any::<bool>(),
        client_carrier in carrier_strat(),
        client_rtt in proptest::option::of(1u32..=120_000),
        client_tier in proptest::option::of(0u8..=MAX_CARRIER_TIER),
        poll_ms in proptest::option::of(1u32..=10_000),
    ) {
        // Current contract (transport_suitability.rs `validate`): an async
        // app declares no target_tick_hz, so Async normalizes it to None.
        let target_tick_hz = if latency_class == LatencyClass::Async {
            None
        } else {
            target_tick_hz
        };
        let decl = TransportSuitability {
            latency_class,
            target_tick_hz,
            max_comfortable_rtt_ms,
            min_carrier_tier,
            supports_asymmetric,
            preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: Some("Degraded on polling".to_owned()),
        };
        prop_assert!(decl.validate().is_ok());

        let json = serde_json::to_string(&decl).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: TransportSuitability =
            serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, decl.clone());

        let client = ClientTransport {
            carrier: client_carrier,
            poll_interval_ms: poll_ms,
            rtt_ms: client_rtt,
            carrier_tier: client_tier,
        };
        let preflight = transport_preflight(&decl, &client);

        // Blocking holds iff carrier_tier is known and strictly below min_carrier_tier.
        let expected_below_tier = match (min_carrier_tier, client_tier) {
            (Some(min_t), Some(cur_t)) => cur_t < min_t,
            _ => false,
        };
        prop_assert_eq!(preflight.blocks(), expected_below_tier);
        prop_assert_eq!(
            preflight.warnings.iter().any(|w| w.kind == TransportWarningKind::BelowMinTier),
            expected_below_tier
        );

        // PollingLatency fires iff carrier does not push and latency_class needs push.
        let expected_poll_lat = !client_carrier.pushes() && latency_class.needs_push();
        prop_assert_eq!(
            preflight.warnings.iter().any(|w| w.kind == TransportWarningKind::PollingLatency),
            expected_poll_lat
        );

        // RttAboveComfort fires iff both rtt_ms and max_comfortable_rtt_ms are Some and rtt > max.
        let expected_rtt = match (client_rtt, max_comfortable_rtt_ms) {
            (Some(r), Some(max_r)) => r > max_r,
            _ => false,
        };
        prop_assert_eq!(
            preflight.warnings.iter().any(|w| w.kind == TransportWarningKind::RttAboveComfort),
            expected_rtt
        );

        // Warnings are emitted in sorted TransportWarningKind order.
        for pair in preflight.warnings.windows(2) {
            prop_assert!(pair[0].kind <= pair[1].kind);
        }
    }

    #[test]
    fn prop_transport_suitability_rejects_out_of_bounds_values(
        over_tick in (MAX_TICK_HZ + 1)..=(MAX_TICK_HZ + 500),
        over_rtt in (MAX_COMFORTABLE_RTT_MS + 1)..=(MAX_COMFORTABLE_RTT_MS + 10_000),
        over_tier in (MAX_CARRIER_TIER + 1)..=u8::MAX,
    ) {
        let base = TransportSuitability {
            latency_class: LatencyClass::Interactive,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: false,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };

        let mut t_zero = base.clone();
        t_zero.target_tick_hz = Some(0);
        prop_assert!(t_zero.validate().is_err());

        let mut t_over = base.clone();
        t_over.target_tick_hz = Some(over_tick);
        prop_assert!(t_over.validate().is_err());

        let mut r_over = base.clone();
        r_over.max_comfortable_rtt_ms = Some(over_rtt);
        prop_assert!(r_over.validate().is_err());

        let mut tier_over = base;
        tier_over.min_carrier_tier = Some(over_tier);
        prop_assert!(tier_over.validate().is_err());
    }

    #[test]
    fn prop_read_mode_and_freshness_narrowing_are_reflexive_and_transitive(
        m1 in read_mode_strat(),
        m2 in read_mode_strat(),
        m3 in read_mode_strat(),
        f1 in freshness_strat(),
        f2 in freshness_strat(),
        f3 in freshness_strat(),
    ) {
        // ReadMode::covers is reflexive and transitive; Live covers all, OneShot never covers Live.
        prop_assert!(m1.covers(m1));
        if m1.covers(m2) && m2.covers(m3) {
            prop_assert!(m1.covers(m3));
        }
        prop_assert!(ReadMode::Live.covers(m1));
        prop_assert!(!ReadMode::OneShot.covers(ReadMode::Live));

        // freshness_narrows is reflexive, transitive, and ServeAndName is the top (widest) element.
        prop_assert!(freshness_narrows(f1, f1));
        prop_assert!(freshness_narrows(f1, FreshnessContract::ServeAndName));
        if freshness_narrows(f1, f2) && freshness_narrows(f2, f3) {
            prop_assert!(freshness_narrows(f1, f3));
        }
        if matches!(f2, FreshnessContract::RequireFreshProof { .. }) {
            prop_assert!(!freshness_narrows(FreshnessContract::ServeAndName, f2));
        }
    }
}
