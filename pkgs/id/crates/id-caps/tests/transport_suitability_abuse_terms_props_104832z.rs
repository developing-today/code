//! Property-based tests for `transport_suitability` and `abuse_terms`
//! (Run 104832z; Refs #4403, Refs #25105).

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS,
    RateTerms,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, TransportWarningKind,
    transport_preflight,
};
use proptest::prelude::*;

fn arb_latency() -> impl Strategy<Value = LatencyClass> {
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

proptest! {
    #[test]
    fn transport_suitability_validates_bounds_and_rejects_out_of_range(
        latency_class in arb_latency(),
        tick_hz in 1_u32..=MAX_TICK_HZ,
        rtt_ms in 1_u32..=MAX_COMFORTABLE_RTT_MS,
        tier in 0_u8..=MAX_CARRIER_TIER,
        asymmetric in any::<bool>(),
    ) {
        let valid = TransportSuitability {
            latency_class,
            target_tick_hz: Some(tick_hz),
            max_comfortable_rtt_ms: Some(rtt_ms),
            min_carrier_tier: Some(tier),
            supports_asymmetric: asymmetric,
            preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: Some("Polling degrades responsiveness.".to_owned()),
        };
        prop_assert!(valid.validate().is_ok());

        // Zero tick_hz refused
        let mut zero_tick = valid.clone();
        zero_tick.target_tick_hz = Some(0);
        prop_assert!(zero_tick.validate().is_err());

        // Above-max tick_hz refused
        let mut hi_tick = valid.clone();
        hi_tick.target_tick_hz = Some(MAX_TICK_HZ + 1);
        prop_assert!(hi_tick.validate().is_err());

        // Above-max RTT refused
        let mut hi_rtt = valid.clone();
        hi_rtt.max_comfortable_rtt_ms = Some(MAX_COMFORTABLE_RTT_MS + 1);
        prop_assert!(hi_rtt.validate().is_err());

        // Above-max tier refused
        let mut hi_tier = valid.clone();
        hi_tier.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
        prop_assert!(hi_tier.validate().is_err());

        // Overlapping preferred and degraded carriers refused
        let mut overlap = valid.clone();
        overlap.degraded_carriers = vec![DeliveryCarrier::Quic];
        prop_assert!(overlap.validate().is_err());

        // Oversized warning refused
        let mut long_warn = valid;
        long_warn.degraded_warning = Some("x".repeat(MAX_WARNING_CHARS + 1));
        prop_assert!(long_warn.validate().is_err());
    }

    #[test]
    fn transport_preflight_invariants_and_blocking_rule(
        latency_class in arb_latency(),
        carrier in arb_carrier(),
        min_tier in 0_u8..=MAX_CARRIER_TIER,
        client_tier in 0_u8..=MAX_CARRIER_TIER,
        poll_interval_ms in proptest::option::of(10_u32..5_000),
        tick_hz in proptest::option::of(1_u32..120),
        rtt_ms in proptest::option::of(1_u32..2_000),
        comfort_rtt in proptest::option::of(10_u32..1_000),
    ) {
        let declared = TransportSuitability {
            latency_class,
            target_tick_hz: tick_hz,
            max_comfortable_rtt_ms: comfort_rtt,
            min_carrier_tier: Some(min_tier),
            supports_asymmetric: false,
            preferred_carriers: vec![DeliveryCarrier::Quic],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: None,
        };
        let client = ClientTransport {
            carrier,
            poll_interval_ms,
            rtt_ms,
            carrier_tier: Some(client_tier),
        };
        let preflight = transport_preflight(&declared, &client);

        // Warnings must be sorted by TransportWarningKind
        for pair in preflight.warnings.windows(2) {
            prop_assert!(pair[0].kind <= pair[1].kind);
        }

        // Only BelowMinTier blocks
        prop_assert_eq!(preflight.blocks(), client_tier < min_tier);
        let has_below_tier = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::BelowMinTier && w.blocking);
        prop_assert_eq!(has_below_tier, client_tier < min_tier);

        // PollingLatency fires iff !carrier.pushes() && latency_class.needs_push()
        let has_poll_latency = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollingLatency);
        prop_assert_eq!(has_poll_latency, !carrier.pushes() && latency_class.needs_push());

        // PollSlowerThanTick fires iff !carrier.pushes() && interval * hz > 1000
        let expected_slower = match (poll_interval_ms, tick_hz) {
            (Some(i), Some(hz)) if !carrier.pushes() => u64::from(i) * u64::from(hz) > 1000,
            _ => false,
        };
        let has_slower = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollSlowerThanTick);
        prop_assert_eq!(has_slower, expected_slower);
    }

    #[test]
    fn rate_terms_validation_and_bucket_limits_invariants(
        burst in 0_u32..=(MAX_BURST + 50),
        window_secs in 0_u32..=(MAX_WINDOW_SECS + 50),
    ) {
        let terms = RateTerms::new(burst, window_secs);
        let should_be_valid = burst >= 1
            && window_secs >= 1
            && burst <= MAX_BURST
            && window_secs <= MAX_WINDOW_SECS
            && burst >= window_secs;
        prop_assert_eq!(terms.validate().is_ok(), should_be_valid);

        let limits = terms.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(
            limits.frames_per_sec,
            u64::from(burst) / u64::from(window_secs.max(1))
        );
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);

        let abuse = AbuseTerms { chat: terms };
        prop_assert_eq!(abuse.validate().is_ok(), should_be_valid);
        let policy = abuse.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
    }
}

#[test]
fn carriers_and_default_abuse_terms_are_consistent() {
    for carrier in DeliveryCarrier::BEST_FIRST {
        assert_eq!(format!("{carrier}"), carrier.as_str());
    }
    assert!(!DeliveryCarrier::Poll.pushes());
    assert!(DeliveryCarrier::Sse.pushes());
    assert!(!DeliveryCarrier::Sse.bidirectional());
    assert!(DeliveryCarrier::WebSocket.bidirectional());
    assert!(DeliveryCarrier::Quic.bidirectional());

    let defaults = AbuseTerms::default();
    assert_eq!(defaults.chat.burst, DEFAULT_CHAT_BURST);
    assert_eq!(defaults.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
    assert!(defaults.validate().is_ok());
}
