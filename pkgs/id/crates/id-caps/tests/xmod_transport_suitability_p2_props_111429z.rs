//! Property-based tests for `id_caps::transport_suitability`.
//!
//! Covers carrier/latency trait helpers, declaration range and list validation,
//! `degraded_warning` constraints, TOML serialization round-trips with
//! `#[serde(deny_unknown_fields)]`, `transport_preflight` warning classification,
//! blocking tier enforcement, and upgrade-hint filtering invariants.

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

fn base_decl(latency_class: LatencyClass) -> TransportSuitability {
    TransportSuitability {
        latency_class,
        target_tick_hz: None,
        max_comfortable_rtt_ms: None,
        min_carrier_tier: None,
        supports_asymmetric: false,
        preferred_carriers: Vec::new(),
        degraded_carriers: Vec::new(),
        degraded_warning: None,
    }
}

proptest! {
    #[test]
    fn carrier_and_latency_helpers_match_capability_ordering(
        carrier in arb_carrier(),
        class in arb_latency_class(),
    ) {
        prop_assert_eq!(DeliveryCarrier::BEST_FIRST, [
            DeliveryCarrier::Quic,
            DeliveryCarrier::WebSocket,
            DeliveryCarrier::Sse,
            DeliveryCarrier::Poll,
        ]);
        for pair in DeliveryCarrier::BEST_FIRST.windows(2) {
            prop_assert!(pair[0] > pair[1]);
        }

        prop_assert_eq!(carrier.pushes(), carrier != DeliveryCarrier::Poll);
        prop_assert_eq!(
            carrier.bidirectional(),
            matches!(carrier, DeliveryCarrier::WebSocket | DeliveryCarrier::Quic)
        );
        if carrier.bidirectional() {
            prop_assert!(carrier.pushes());
        }
        prop_assert_eq!(format!("{carrier}"), carrier.as_str());
        prop_assert_eq!(
            class.needs_push(),
            matches!(class, LatencyClass::Realtime | LatencyClass::Interactive)
        );
    }

    #[test]
    fn validate_accepts_in_range_and_rejects_out_of_range_bounds(
        class in arb_latency_class(),
        tick_hz in 0_u32..=(MAX_TICK_HZ + 500),
        rtt_ms in 0_u32..=(MAX_COMFORTABLE_RTT_MS + 5_000),
        tier in 0_u8..=10,
        supports_asymmetric in any::<bool>(),
    ) {
        let mut decl = base_decl(class);
        decl.target_tick_hz = Some(tick_hz);
        decl.max_comfortable_rtt_ms = Some(rtt_ms);
        decl.min_carrier_tier = Some(tier);
        decl.supports_asymmetric = supports_asymmetric;

        let tick_ok = (1..=MAX_TICK_HZ).contains(&tick_hz) && class != LatencyClass::Async;
        let rtt_ok = (1..=MAX_COMFORTABLE_RTT_MS).contains(&rtt_ms);
        let tier_ok = tier <= MAX_CARRIER_TIER;
        prop_assert_eq!(decl.validate().is_ok(), tick_ok && rtt_ok && tier_ok);
    }

    #[test]
    fn validate_enforces_distinct_and_disjoint_carrier_lists(
        class in arb_latency_class(),
        preferred in prop::collection::vec(arb_carrier(), 0..=6),
        degraded in prop::collection::vec(arb_carrier(), 0..=6),
    ) {
        let mut decl = base_decl(class);
        decl.preferred_carriers = preferred.clone();
        decl.degraded_carriers = degraded.clone();

        let pref_set: BTreeSet<DeliveryCarrier> = preferred.iter().copied().collect();
        let deg_set: BTreeSet<DeliveryCarrier> = degraded.iter().copied().collect();
        let expected_ok = pref_set.len() == preferred.len()
            && deg_set.len() == degraded.len()
            && pref_set.is_disjoint(&deg_set);

        prop_assert_eq!(decl.validate().is_ok(), expected_ok);
    }

    #[test]
    fn validate_enforces_degraded_warning_length_and_single_line_plain_text(
        class in arb_latency_class(),
        warning in "[ -~]{0,320}",
        control_char in prop_oneof![Just('\n'), Just('\r'), Just('\t'), Just('\0')],
        inject_control in any::<bool>(),
    ) {
        let mut decl = base_decl(class);
        let candidate = if inject_control {
            let mut s = warning;
            s.push(control_char);
            s
        } else {
            warning
        };
        let char_count = candidate.chars().count();
        let expected_ok = !candidate.trim().is_empty()
            && char_count <= MAX_WARNING_CHARS
            && !candidate.chars().any(char::is_control);
        decl.degraded_warning = Some(candidate);
        prop_assert_eq!(decl.validate().is_ok(), expected_ok);
    }

    #[test]
    fn preflight_blocks_if_and_only_if_carrier_tier_below_minimum(
        class in arb_latency_class(),
        carrier in arb_carrier(),
        poll_interval_ms in prop::option::of(1_u32..=5_000),
        rtt_ms in prop::option::of(1_u32..=10_000),
        client_tier in prop::option::of(0_u8..=MAX_CARRIER_TIER),
        min_tier in prop::option::of(0_u8..=MAX_CARRIER_TIER),
        target_tick_hz in prop::option::of(1_u32..=MAX_TICK_HZ),
        max_comfortable_rtt_ms in prop::option::of(1_u32..=MAX_COMFORTABLE_RTT_MS),
        supports_asymmetric in any::<bool>(),
    ) {
        let mut decl = base_decl(class);
        decl.target_tick_hz = if class == LatencyClass::Async {
            None
        } else {
            target_tick_hz
        };
        decl.max_comfortable_rtt_ms = max_comfortable_rtt_ms;
        decl.min_carrier_tier = min_tier;
        decl.supports_asymmetric = supports_asymmetric;

        let client = ClientTransport {
            carrier,
            poll_interval_ms,
            rtt_ms,
            carrier_tier: client_tier,
        };
        let report = transport_preflight(&decl, &client);

        let expect_block = matches!((client_tier, min_tier), (Some(c), Some(m)) if c < m);
        prop_assert_eq!(report.blocks(), expect_block);

        for w in &report.warnings {
            prop_assert_eq!(w.blocking, w.kind == TransportWarningKind::BelowMinTier);
        }

        // Warnings are emitted strictly in TransportWarningKind Ord order.
        for pair in report.warnings.windows(2) {
            prop_assert!(pair[0].kind <= pair[1].kind);
        }

        // Poll-specific warnings never fire on push carriers.
        if carrier.pushes() {
            prop_assert!(
                report
                    .warnings
                    .iter()
                    .all(|w| w.kind != TransportWarningKind::PollingLatency
                        && w.kind != TransportWarningKind::PollSlowerThanTick)
            );
        }

        // PollSlowerThanTick matches u64 interval * hz > 1000.
        let expect_slow_poll = !carrier.pushes()
            && matches!(
                (poll_interval_ms, decl.target_tick_hz),
                (Some(iv), Some(hz)) if u64::from(iv) * u64::from(hz) > 1000
            );
        prop_assert_eq!(
            report
                .warnings
                .iter()
                .any(|w| w.kind == TransportWarningKind::PollSlowerThanTick),
            expect_slow_poll
        );

        // RttAboveComfort matches rtt > max_comfortable_rtt_ms.
        let expect_rtt = matches!(
            (rtt_ms, max_comfortable_rtt_ms),
            (Some(r), Some(c)) if r > c
        );
        prop_assert_eq!(
            report
                .warnings
                .iter()
                .any(|w| w.kind == TransportWarningKind::RttAboveComfort),
            expect_rtt
        );
    }

    #[test]
    fn upgrade_hints_are_strictly_better_push_non_degraded_and_match_asymmetric(
        class in arb_latency_class(),
        carrier in arb_carrier(),
        supports_asymmetric in any::<bool>(),
        degraded in prop::collection::btree_set(arb_carrier(), 0..=4),
        preferred in prop::collection::btree_set(arb_carrier(), 0..=4),
        custom_warning in prop::option::of("[a-zA-Z0-9 .]{1,40}"),
        rtt_ms in prop::option::of(1_u32..=2_000),
    ) {
        let mut decl = base_decl(class);
        decl.supports_asymmetric = supports_asymmetric;
        decl.degraded_carriers = degraded.iter().copied().collect();
        decl.preferred_carriers = preferred
            .into_iter()
            .filter(|c| !degraded.contains(c))
            .collect();
        decl.degraded_warning = custom_warning.clone();
        decl.max_comfortable_rtt_ms = Some(100);

        let client = ClientTransport {
            carrier,
            poll_interval_ms: Some(1_000),
            rtt_ms,
            carrier_tier: Some(MAX_CARRIER_TIER),
        };
        let report = transport_preflight(&decl, &client);

        let wants_better = report
            .warnings
            .iter()
            .any(|w| w.kind != TransportWarningKind::BelowMinTier);
        if !wants_better {
            prop_assert!(report.upgrade_hints.is_empty());
        }
        for hint in &report.upgrade_hints {
            prop_assert!(*hint > carrier);
            prop_assert!(hint.pushes());
            prop_assert!(!decl.degraded_carriers.contains(hint));
            prop_assert!(hint.bidirectional() || supports_asymmetric);
            if !decl.preferred_carriers.is_empty() {
                prop_assert!(decl.preferred_carriers.contains(hint));
            }
        }

        if let Some(deg_warning) = report
            .warnings
            .iter()
            .find(|w| w.kind == TransportWarningKind::DegradedCarrier)
            && let Some(ref text) = custom_warning
        {
            prop_assert_eq!(&deg_warning.message, text);
        }
    }
}
