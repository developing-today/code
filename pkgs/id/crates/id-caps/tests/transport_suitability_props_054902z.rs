//! Property-based tests for `id_caps::transport_suitability` (Run 054902z).
//!
//! Covers `DeliveryCarrier` ordering/predicates, `TransportSuitability::validate`
//! acceptance and rejection boundaries, serde/TOML round-trips, overflow-safe
//! `transport_preflight` warning predicates, blocking semantics, and upgrade
//! hint invariants.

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

fn arb_valid_warning() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        "[a-zA-Z0-9][a-zA-Z0-9 .,;:_-]{0,80}".prop_map(Some),
    ]
}

fn arb_valid_declaration() -> impl Strategy<Value = TransportSuitability> {
    (
        arb_latency_class(),
        prop::option::of(1u32..=MAX_TICK_HZ),
        prop::option::of(1u32..=MAX_COMFORTABLE_RTT_MS),
        prop::option::of(0u8..=MAX_CARRIER_TIER),
        any::<bool>(),
        prop::collection::btree_set(arb_carrier(), 0..=4),
        prop::collection::btree_set(arb_carrier(), 0..=4),
        arb_valid_warning(),
    )
        .prop_map(
            |(
                latency_class,
                raw_tick,
                max_comfortable_rtt_ms,
                min_carrier_tier,
                supports_asymmetric,
                pref_set,
                raw_deg_set,
                degraded_warning,
            )| {
                let target_tick_hz = if latency_class == LatencyClass::Async {
                    None
                } else {
                    raw_tick
                };
                let preferred_carriers: Vec<DeliveryCarrier> = pref_set.iter().copied().collect();
                let degraded_carriers: Vec<DeliveryCarrier> = raw_deg_set
                    .into_iter()
                    .filter(|c| !pref_set.contains(c))
                    .collect();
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

fn arb_client() -> impl Strategy<Value = ClientTransport> {
    (
        arb_carrier(),
        prop::option::of(prop_oneof![
            0u32..=5_000,
            Just(u32::MAX),
        ]),
        prop::option::of(0u32..=120_000),
        prop::option::of(0u8..=5),
    )
        .prop_map(|(carrier, poll_interval_ms, rtt_ms, carrier_tier)| {
            ClientTransport {
                carrier,
                poll_interval_ms,
                rtt_ms,
                carrier_tier,
            }
        })
}

proptest! {
    #[test]
    fn delivery_carrier_ordering_predicates_and_json_roundtrip(
        carrier in arb_carrier(),
    ) {
        for pair in DeliveryCarrier::BEST_FIRST.windows(2) {
            if let (Some(higher), Some(lower)) = (pair.first(), pair.get(1)) {
                prop_assert!(higher > lower);
            }
        }
        prop_assert_eq!(format!("{carrier}"), carrier.as_str());
        if carrier.bidirectional() {
            prop_assert!(carrier.pushes());
        }
        prop_assert_eq!(carrier.pushes(), carrier != DeliveryCarrier::Poll);

        let encoded = serde_json::to_string(&carrier);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<DeliveryCarrier, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(carrier));
        }
    }

    #[test]
    fn valid_declarations_pass_validate_and_roundtrip_serde(
        decl in arb_valid_declaration(),
    ) {
        prop_assert!(decl.validate().is_ok());

        let json_res = serde_json::to_string(&decl);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let back: Result<TransportSuitability, _> = serde_json::from_str(&json);
            prop_assert_eq!(back.ok(), Some(decl.clone()));
        }

        let toml_res = toml::to_string(&decl);
        prop_assert!(toml_res.is_ok());
        if let Ok(doc) = toml_res {
            let back: Result<TransportSuitability, _> = toml::from_str(&doc);
            prop_assert_eq!(back.ok(), Some(decl));
        }
    }

    #[test]
    fn invalid_ranges_and_conflicts_are_rejected(
        bad_tick in prop_oneof![Just(0u32), (MAX_TICK_HZ + 1)..=u32::MAX],
        bad_rtt in prop_oneof![Just(0u32), (MAX_COMFORTABLE_RTT_MS + 1)..=u32::MAX],
        bad_tier in (MAX_CARRIER_TIER + 1)..=u8::MAX,
        carrier in arb_carrier(),
        extra_chars in 1usize..=40,
    ) {
        let base = TransportSuitability {
            latency_class: LatencyClass::Realtime,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: false,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };

        let mut tick_bad = base.clone();
        tick_bad.target_tick_hz = Some(bad_tick);
        prop_assert!(tick_bad.validate().is_err());

        let mut async_tick = base.clone();
        async_tick.latency_class = LatencyClass::Async;
        async_tick.target_tick_hz = Some(10);
        prop_assert!(async_tick.validate().is_err());

        let mut rtt_bad = base.clone();
        rtt_bad.max_comfortable_rtt_ms = Some(bad_rtt);
        prop_assert!(rtt_bad.validate().is_err());

        let mut tier_bad = base.clone();
        tier_bad.min_carrier_tier = Some(bad_tier);
        prop_assert!(tier_bad.validate().is_err());

        let mut dup_pref = base.clone();
        dup_pref.preferred_carriers = vec![carrier, carrier];
        prop_assert!(dup_pref.validate().is_err());

        let mut overlap = base.clone();
        overlap.preferred_carriers = vec![carrier];
        overlap.degraded_carriers = vec![carrier];
        prop_assert!(overlap.validate().is_err());

        let mut long_warn = base.clone();
        long_warn.degraded_warning = Some("x".repeat(MAX_WARNING_CHARS + extra_chars));
        prop_assert!(long_warn.validate().is_err());

        let mut ctrl_warn = base;
        ctrl_warn.degraded_warning = Some(String::from("line1\nline2"));
        prop_assert!(ctrl_warn.validate().is_err());
    }

    #[test]
    fn preflight_blocking_iff_below_min_tier_and_exact_warning_predicates(
        decl in arb_valid_declaration(),
        client in arb_client(),
    ) {
        let report = transport_preflight(&decl, &client);

        let expected_below_tier = matches!(
            (client.carrier_tier, decl.min_carrier_tier),
            (Some(tier), Some(min)) if tier < min
        );
        prop_assert_eq!(report.blocks(), expected_below_tier);

        // Strict TransportWarningKind ordering with no duplicates.
        for pair in report.warnings.windows(2) {
            if let (Some(a), Some(b)) = (pair.first(), pair.get(1)) {
                prop_assert!(a.kind < b.kind);
            }
        }

        let kinds: BTreeSet<TransportWarningKind> =
            report.warnings.iter().map(|w| w.kind).collect();

        for w in &report.warnings {
            prop_assert_eq!(w.blocking, w.kind == TransportWarningKind::BelowMinTier);
            prop_assert!(!w.message.is_empty());
        }

        let expect_polling_latency = !client.carrier.pushes() && decl.latency_class.needs_push();
        let expect_poll_slower = !client.carrier.pushes()
            && matches!(
                (client.poll_interval_ms, decl.target_tick_hz),
                (Some(interval), Some(hz)) if u64::from(interval) * u64::from(hz) > 1000
            );
        let expect_asymmetric = client.carrier == DeliveryCarrier::Sse
            && decl.latency_class.needs_push()
            && !decl.supports_asymmetric;
        let expect_rtt = matches!(
            (client.rtt_ms, decl.max_comfortable_rtt_ms),
            (Some(rtt), Some(comfort)) if rtt > comfort
        );
        let expect_degraded = decl.degraded_carriers.contains(&client.carrier);

        prop_assert_eq!(kinds.contains(&TransportWarningKind::PollingLatency), expect_polling_latency);
        prop_assert_eq!(kinds.contains(&TransportWarningKind::PollSlowerThanTick), expect_poll_slower);
        prop_assert_eq!(kinds.contains(&TransportWarningKind::AsymmetricCarrier), expect_asymmetric);
        prop_assert_eq!(kinds.contains(&TransportWarningKind::RttAboveComfort), expect_rtt);
        prop_assert_eq!(kinds.contains(&TransportWarningKind::DegradedCarrier), expect_degraded);
        prop_assert_eq!(kinds.contains(&TransportWarningKind::BelowMinTier), expected_below_tier);

        if let Some(deg_warning) = report
            .warnings
            .iter()
            .find(|w| w.kind == TransportWarningKind::DegradedCarrier)
        {
            if let Some(custom) = &decl.degraded_warning {
                prop_assert_eq!(&deg_warning.message, custom);
            } else {
                prop_assert!(deg_warning.message.contains(client.carrier.as_str()));
            }
        }
    }

    #[test]
    fn preflight_upgrade_hints_are_strictly_better_and_only_for_suitability_warnings(
        decl in arb_valid_declaration(),
        client in arb_client(),
    ) {
        let report = transport_preflight(&decl, &client);
        let has_non_tier_warning = report
            .warnings
            .iter()
            .any(|w| w.kind != TransportWarningKind::BelowMinTier);

        if !has_non_tier_warning {
            prop_assert!(report.upgrade_hints.is_empty());
        }

        for hint in &report.upgrade_hints {
            prop_assert!(*hint > client.carrier);
            prop_assert!(hint.pushes());
            prop_assert!(!decl.degraded_carriers.contains(hint));
            prop_assert!(hint.bidirectional() || decl.supports_asymmetric);
        }
    }
}
