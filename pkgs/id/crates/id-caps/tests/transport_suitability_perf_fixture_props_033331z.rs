//! Property-based tests for `transport_suitability` and `platform_performance_fixture` (Run `033331z`).

use id_caps::platform_performance_fixture::{EcsWorkloadFixture, PerformanceFixtureError};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, transport_preflight,
};
use proptest::prelude::*;

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    prop::sample::select(DeliveryCarrier::BEST_FIRST.to_vec())
}

fn arb_non_async_latency() -> impl Strategy<Value = LatencyClass> {
    prop::sample::select(vec![
        LatencyClass::Realtime,
        LatencyClass::Interactive,
        LatencyClass::TurnBased,
    ])
}

proptest! {
    #[test]
    fn transport_suitability_validates_in_range_and_rejects_out_of_range(
        latency_class in arb_non_async_latency(),
        hz in 1u32..=MAX_TICK_HZ,
        rtt in 1u32..=MAX_COMFORTABLE_RTT_MS,
        tier in 0u8..=MAX_CARRIER_TIER,
        over_hz in (MAX_TICK_HZ + 1)..=(MAX_TICK_HZ + 500),
        over_rtt in (MAX_COMFORTABLE_RTT_MS + 1)..=(MAX_COMFORTABLE_RTT_MS + 5000),
        over_tier in (MAX_CARRIER_TIER + 1)..=10u8,
    ) {
        let valid = TransportSuitability {
            latency_class,
            target_tick_hz: Some(hz),
            max_comfortable_rtt_ms: Some(rtt),
            min_carrier_tier: Some(tier),
            supports_asymmetric: false,
            preferred_carriers: vec![DeliveryCarrier::Quic],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: Some("Degraded transport".to_owned()),
        };
        prop_assert!(valid.validate().is_ok());

        let mut bad_hz = valid.clone();
        bad_hz.target_tick_hz = Some(over_hz);
        prop_assert!(bad_hz.validate().is_err());

        let mut zero_hz = valid.clone();
        zero_hz.target_tick_hz = Some(0);
        prop_assert!(zero_hz.validate().is_err());

        let mut bad_rtt = valid.clone();
        bad_rtt.max_comfortable_rtt_ms = Some(over_rtt);
        prop_assert!(bad_rtt.validate().is_err());

        let mut bad_tier = valid.clone();
        bad_tier.min_carrier_tier = Some(over_tier);
        prop_assert!(bad_tier.validate().is_err());

        let mut overlap = valid;
        overlap.degraded_carriers.push(DeliveryCarrier::Quic);
        prop_assert!(overlap.validate().is_err());
    }

    #[test]
    fn transport_suitability_rejects_async_tick_and_overlong_warning(
        hz in 1u32..=MAX_TICK_HZ,
        extra in 1usize..32usize,
    ) {
        let async_with_tick = TransportSuitability {
            latency_class: LatencyClass::Async,
            target_tick_hz: Some(hz),
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: true,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        prop_assert!(async_with_tick.validate().is_err());

        let long_warn = TransportSuitability {
            latency_class: LatencyClass::Async,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: true,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: Some("w".repeat(MAX_WARNING_CHARS + extra)),
        };
        prop_assert!(long_warn.validate().is_err());
    }

    #[test]
    fn transport_preflight_blocks_below_min_carrier_tier(
        carrier in arb_carrier(),
        min_tier in 1u8..=MAX_CARRIER_TIER,
        client_tier in 0u8..=MAX_CARRIER_TIER,
    ) {
        let suitability = TransportSuitability {
            latency_class: LatencyClass::Async,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: Some(min_tier),
            supports_asymmetric: true,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        let client = ClientTransport {
            carrier,
            poll_interval_ms: None,
            rtt_ms: None,
            carrier_tier: Some(client_tier),
        };
        let report = transport_preflight(&suitability, &client);
        prop_assert_eq!(report.blocks(), client_tier < min_tier);
    }

    #[test]
    fn ecs_workload_fixture_validates_zero_overflow_and_determinism(
        entities in 1u64..128u64,
        updates in 1u64..32u64,
    ) {
        prop_assert_eq!(
            EcsWorkloadFixture::new(0, updates),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(entities, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 2),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let Ok(fx) = EcsWorkloadFixture::new(entities, updates) else {
            prop_assert!(false, "small positive fixture must construct");
            return Ok(());
        };
        prop_assert_eq!(fx.entity_count(), entities);
        prop_assert_eq!(fx.updates_per_batch(), updates);
        prop_assert_eq!(fx.update_operations_per_batch(), entities * updates);

        let d1 = fx.digest();
        let d2 = fx.digest();
        prop_assert_eq!(d1.len(), 64);
        prop_assert_eq!(d1, d2);

        let c1 = fx.run_batch();
        let c2 = fx.run_batch();
        prop_assert!(c1.is_ok());
        prop_assert_eq!(c1, c2);
    }
}
