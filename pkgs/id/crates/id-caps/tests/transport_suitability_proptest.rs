#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `id_caps::transport_suitability`.

use std::collections::BTreeSet;

use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, TransportWarningKind,
    transport_preflight,
};
use proptest::prelude::*;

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

fn arb_plain_warning() -> impl Strategy<Value = String> {
    "[A-Za-z0-9][A-Za-z0-9 .,;:_-]{0,80}".prop_map(|s| s)
}

fn arb_valid_suitability() -> impl Strategy<Value = TransportSuitability> {
    (
        arb_latency_class(),
        prop::option::of(1_u32..=MAX_TICK_HZ),
        prop::option::of(1_u32..=MAX_COMFORTABLE_RTT_MS),
        prop::option::of(0_u8..=MAX_CARRIER_TIER),
        any::<bool>(),
        prop::collection::vec(arb_carrier(), 0..=4),
        prop::collection::vec(arb_carrier(), 0..=4),
        prop::option::of(arb_plain_warning()),
    )
        .prop_map(
            |(
                latency_class,
                raw_tick,
                max_comfortable_rtt_ms,
                min_carrier_tier,
                supports_asymmetric,
                raw_pref,
                raw_deg,
                degraded_warning,
            )| {
                let target_tick_hz = if latency_class == LatencyClass::Async {
                    None
                } else {
                    raw_tick
                };
                let mut preferred_carriers = Vec::new();
                for c in raw_pref {
                    if !preferred_carriers.contains(&c) {
                        preferred_carriers.push(c);
                    }
                }
                let mut degraded_carriers = Vec::new();
                for c in raw_deg {
                    if !preferred_carriers.contains(&c) && !degraded_carriers.contains(&c) {
                        degraded_carriers.push(c);
                    }
                }
                TransportSuitability {
                    latency_class,
                    target_tick_hz,
                    max_comfortable_rtt_ms,
                    min_carrier_tier,
                    supports_asymmetric,
                    preferred_carriers,
                    degraded_carriers,
                    degraded_warning,
                }
            },
        )
}

fn arb_client_transport() -> impl Strategy<Value = ClientTransport> {
    (
        arb_carrier(),
        prop::option::of(0_u32..=120_000),
        prop::option::of(0_u32..=120_000),
        prop::option::of(0_u8..=MAX_CARRIER_TIER),
    )
        .prop_map(
            |(carrier, poll_interval_ms, rtt_ms, carrier_tier)| ClientTransport {
                carrier,
                poll_interval_ms,
                rtt_ms,
                carrier_tier,
            },
        )
}

proptest! {
    #[test]
    fn valid_declaration_roundtrips_toml_and_json(decl in arb_valid_suitability()) {
        prop_assert!(decl.validate().is_ok());

        let json = serde_json::to_string(&decl).unwrap();
        let from_json: TransportSuitability = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decl, &from_json);
        prop_assert!(from_json.validate().is_ok());

        let toml_str = toml::to_string(&decl).unwrap();
        let from_toml: TransportSuitability = toml::from_str(&toml_str).unwrap();
        prop_assert_eq!(&decl, &from_toml);
        prop_assert!(from_toml.validate().is_ok());
    }

    #[test]
    fn validate_rejects_out_of_range_and_conflicting_declarations(
        mut decl in arb_valid_suitability(),
        bad_tick in prop_oneof![Just(0_u32), (MAX_TICK_HZ + 1)..=u32::MAX],
        bad_rtt in prop_oneof![Just(0_u32), (MAX_COMFORTABLE_RTT_MS + 1)..=u32::MAX],
        bad_tier in (MAX_CARRIER_TIER + 1)..=u8::MAX,
        dup_carrier in arb_carrier(),
    ) {
        // Invalid tick rate
        let mut d_tick = decl.clone();
        d_tick.latency_class = LatencyClass::Realtime;
        d_tick.target_tick_hz = Some(bad_tick);
        prop_assert!(d_tick.validate().is_err());

        // Async with any tick rate
        let mut d_async = decl.clone();
        d_async.latency_class = LatencyClass::Async;
        d_async.target_tick_hz = Some(10);
        prop_assert!(d_async.validate().is_err());

        // Invalid RTT
        let mut d_rtt = decl.clone();
        d_rtt.max_comfortable_rtt_ms = Some(bad_rtt);
        prop_assert!(d_rtt.validate().is_err());

        // Invalid tier
        let mut d_tier = decl.clone();
        d_tier.min_carrier_tier = Some(bad_tier);
        prop_assert!(d_tier.validate().is_err());

        // Duplicate preferred carrier
        let mut d_dup = decl.clone();
        d_dup.preferred_carriers = vec![dup_carrier, dup_carrier];
        d_dup.degraded_carriers.clear();
        prop_assert!(d_dup.validate().is_err());

        // Overlapping preferred and degraded carrier
        let mut d_overlap = decl.clone();
        d_overlap.preferred_carriers = vec![dup_carrier];
        d_overlap.degraded_carriers = vec![dup_carrier];
        prop_assert!(d_overlap.validate().is_err());

        // Overlong warning or control character in warning
        decl.degraded_warning = Some("a".repeat(MAX_WARNING_CHARS + 1));
        prop_assert!(decl.validate().is_err());

        decl.degraded_warning = Some("line one\nline two".to_owned());
        prop_assert!(decl.validate().is_err());
    }

    #[test]
    fn preflight_warnings_are_ordered_unique_and_blocks_iff_below_min_tier(
        decl in arb_valid_suitability(),
        client in arb_client_transport(),
    ) {
        let report = transport_preflight(&decl, &client);

        // Strictly increasing TransportWarningKind (implies sorted + unique)
        for pair in report.warnings.windows(2) {
            prop_assert!(pair[0].kind < pair[1].kind);
        }

        let has_below_min = report
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::BelowMinTier);
        let expected_below_min = matches!(
            (client.carrier_tier, decl.min_carrier_tier),
            (Some(tier), Some(min)) if tier < min
        );
        prop_assert_eq!(has_below_min, expected_below_min);
        prop_assert_eq!(report.blocks(), expected_below_min);

        for w in &report.warnings {
            prop_assert_eq!(w.blocking, w.kind == TransportWarningKind::BelowMinTier);
            prop_assert!(!w.message.is_empty());
        }
    }

    #[test]
    fn upgrade_hints_satisfy_capability_push_and_asymmetry_invariants(
        decl in arb_valid_suitability(),
        client in arb_client_transport(),
    ) {
        let report = transport_preflight(&decl, &client);
        let has_advisory = report
            .warnings
            .iter()
            .any(|w| w.kind != TransportWarningKind::BelowMinTier);

        if !has_advisory {
            prop_assert!(report.upgrade_hints.is_empty());
        }

        for hint in &report.upgrade_hints {
            prop_assert!(*hint > client.carrier);
            prop_assert!(hint.pushes());
            prop_assert!(!decl.degraded_carriers.contains(hint));
            prop_assert!(hint.bidirectional() || decl.supports_asymmetric);
        }
    }

    #[test]
    fn preflight_warnings_are_monotonic_under_worse_rtt_and_lower_tier(
        decl in arb_valid_suitability(),
        carrier in arb_carrier(),
        poll_interval_ms in prop::option::of(1_u32..=10_000),
        rtt_low in 0_u32..=50_000,
        rtt_delta in 0_u32..=50_000,
        tier_high in 0_u8..=MAX_CARRIER_TIER,
        tier_drop in 0_u8..=MAX_CARRIER_TIER,
    ) {
        let better_client = ClientTransport {
            carrier,
            poll_interval_ms,
            rtt_ms: Some(rtt_low),
            carrier_tier: Some(tier_high),
        };
        let worse_client = ClientTransport {
            carrier,
            poll_interval_ms,
            rtt_ms: Some(rtt_low.saturating_add(rtt_delta)),
            carrier_tier: Some(tier_high.saturating_sub(tier_drop)),
        };

        let better_kinds: BTreeSet<_> = transport_preflight(&decl, &better_client)
            .warnings
            .into_iter()
            .map(|w| w.kind)
            .collect();
        let worse_kinds: BTreeSet<_> = transport_preflight(&decl, &worse_client)
            .warnings
            .into_iter()
            .map(|w| w.kind)
            .collect();

        prop_assert!(better_kinds.is_subset(&worse_kinds));
    }
}
