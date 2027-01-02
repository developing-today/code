//! Property-based tests for `id_caps::transport_suitability` (Run 113254z).
//!
//! Covers `TransportSuitability::validate`, `DeliveryCarrier` ordering and
//! capability predicates, `LatencyClass::needs_push`, `transport_preflight`
//! warning ordering/uniqueness/exact predicates, `blocks()` blocking semantics,
//! `upgrade_hints` filtering and suppression, and serde round-trip /
//! `deny_unknown_fields` invariants.

#![forbid(unsafe_code)]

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

fn arb_disjoint_carrier_lists()
-> impl Strategy<Value = (Vec<DeliveryCarrier>, Vec<DeliveryCarrier>)> {
    proptest::collection::vec(0_u8..=2_u8, 4).prop_map(|assignments| {
        let mut preferred = Vec::new();
        let mut degraded = Vec::new();
        for (carrier, bucket) in DeliveryCarrier::BEST_FIRST.into_iter().zip(assignments) {
            match bucket {
                1 => preferred.push(carrier),
                2 => degraded.push(carrier),
                _ => {}
            }
        }
        (preferred, degraded)
    })
}

fn arb_valid_warning() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        "[A-Za-z0-9][A-Za-z0-9 .,;:!?-]{0,60}".prop_map(Some),
    ]
}

fn arb_valid_suitability() -> impl Strategy<Value = TransportSuitability> {
    (
        arb_latency_class(),
        prop::option::of(1_u32..=MAX_TICK_HZ),
        prop::option::of(1_u32..=MAX_COMFORTABLE_RTT_MS),
        prop::option::of(0_u8..=MAX_CARRIER_TIER),
        any::<bool>(),
        arb_disjoint_carrier_lists(),
        arb_valid_warning(),
    )
        .prop_map(
            |(
                latency_class,
                raw_hz,
                max_comfortable_rtt_ms,
                min_carrier_tier,
                supports_asymmetric,
                (preferred_carriers, degraded_carriers),
                degraded_warning,
            )| {
                let target_tick_hz = if latency_class == LatencyClass::Async {
                    None
                } else {
                    raw_hz
                };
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
        prop::option::of(0_u32..=10_000_u32),
        prop::option::of(0_u32..=120_000_u32),
        prop::option::of(0_u8..=5_u8),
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

fn base_valid_suitability() -> TransportSuitability {
    TransportSuitability {
        latency_class: LatencyClass::Interactive,
        target_tick_hz: Some(20),
        max_comfortable_rtt_ms: Some(150),
        min_carrier_tier: Some(2),
        supports_asymmetric: false,
        preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
        degraded_carriers: vec![DeliveryCarrier::Poll],
        degraded_warning: Some(String::from("Use WebSocket or QUIC for smoother updates.")),
    }
}

#[test]
fn delivery_carrier_ordering_predicates_and_wire_names_are_consistent() -> Result<(), String> {
    assert!(DeliveryCarrier::Poll < DeliveryCarrier::Sse);
    assert!(DeliveryCarrier::Sse < DeliveryCarrier::WebSocket);
    assert!(DeliveryCarrier::WebSocket < DeliveryCarrier::Quic);

    for pair in DeliveryCarrier::BEST_FIRST.windows(2) {
        assert!(pair[0] > pair[1]);
    }

    for carrier in DeliveryCarrier::BEST_FIRST {
        assert_eq!(carrier.to_string(), carrier.as_str());
        if carrier.bidirectional() {
            assert!(carrier.pushes());
        }
        let encoded = serde_json::to_string(&carrier).map_err(|err| err.to_string())?;
        assert_eq!(encoded, format!("\"{}\"", carrier.as_str()));
        let decoded: DeliveryCarrier =
            serde_json::from_str(&encoded).map_err(|err| err.to_string())?;
        assert_eq!(decoded, carrier);
    }

    assert!(LatencyClass::Realtime.needs_push());
    assert!(LatencyClass::Interactive.needs_push());
    assert!(!LatencyClass::TurnBased.needs_push());
    assert!(!LatencyClass::Async.needs_push());
    Ok(())
}

#[test]
fn serde_rejects_unknown_fields_in_toml_and_json() {
    let bad_toml = "latency_class = \"realtime\"\nextra_key = true\n";
    let toml_res: Result<TransportSuitability, _> = toml::from_str(bad_toml);
    assert!(toml_res.is_err());

    let bad_json = r#"{"latency_class":"realtime","extra_key":true}"#;
    let json_res: Result<TransportSuitability, _> = serde_json::from_str(bad_json);
    assert!(json_res.is_err());
}

proptest! {
    #[test]
    fn validate_accepts_every_in_range_disjoint_declaration_and_roundtrips(
        decl in arb_valid_suitability(),
    ) {
        prop_assert!(decl.validate().is_ok());

        let json = serde_json::to_string(&decl)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let from_json: TransportSuitability = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(&from_json, &decl);

        let toml_text = toml::to_string(&decl)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let from_toml: TransportSuitability = toml::from_str(&toml_text)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(&from_toml, &decl);
    }

    #[test]
    fn validate_rejects_invalid_numeric_bounds_and_async_tick_rate(
        bad_hz in prop_oneof![Just(0_u32), (MAX_TICK_HZ + 1)..=u32::MAX],
        valid_hz in 1_u32..=MAX_TICK_HZ,
        bad_rtt in prop_oneof![Just(0_u32), (MAX_COMFORTABLE_RTT_MS + 1)..=u32::MAX],
        bad_tier in (MAX_CARRIER_TIER + 1)..=u8::MAX,
    ) {
        let mut d1 = base_valid_suitability();
        d1.target_tick_hz = Some(bad_hz);
        let err1 = d1.validate().err().ok_or_else(|| TestCaseError::fail("expected tick error"))?;
        prop_assert!(err1.to_string().starts_with("[platforms.transport]: "));

        let mut d2 = base_valid_suitability();
        d2.latency_class = LatencyClass::Async;
        d2.target_tick_hz = Some(valid_hz);
        prop_assert!(d2.validate().is_err());

        let mut d3 = base_valid_suitability();
        d3.max_comfortable_rtt_ms = Some(bad_rtt);
        prop_assert!(d3.validate().is_err());

        let mut d4 = base_valid_suitability();
        d4.min_carrier_tier = Some(bad_tier);
        prop_assert!(d4.validate().is_err());
    }

    #[test]
    fn validate_rejects_duplicate_overlap_and_bad_warnings(
        carrier in arb_carrier(),
        extra_chars in 1_usize..=40_usize,
        spaces in 0_usize..=16_usize,
    ) {
        let mut dup_pref = base_valid_suitability();
        dup_pref.preferred_carriers = vec![carrier, carrier];
        dup_pref.degraded_carriers.clear();
        prop_assert!(dup_pref.validate().is_err());

        let mut dup_deg = base_valid_suitability();
        dup_deg.preferred_carriers.clear();
        dup_deg.degraded_carriers = vec![carrier, carrier];
        prop_assert!(dup_deg.validate().is_err());

        let mut overlap = base_valid_suitability();
        overlap.preferred_carriers = vec![carrier];
        overlap.degraded_carriers = vec![carrier];
        prop_assert!(overlap.validate().is_err());

        let mut blank_warn = base_valid_suitability();
        blank_warn.degraded_warning = Some(" ".repeat(spaces));
        prop_assert!(blank_warn.validate().is_err());

        let mut overlong_warn = base_valid_suitability();
        overlong_warn.degraded_warning = Some("a".repeat(MAX_WARNING_CHARS + extra_chars));
        prop_assert!(overlong_warn.validate().is_err());

        let mut multiline_warn = base_valid_suitability();
        multiline_warn.degraded_warning = Some(String::from("line one\nline two"));
        prop_assert!(multiline_warn.validate().is_err());
    }

    #[test]
    fn preflight_warnings_are_strictly_ordered_unique_and_exact(
        decl in arb_valid_suitability(),
        client in arb_client_transport(),
    ) {
        let result = transport_preflight(&decl, &client);
        let repeat = transport_preflight(&decl, &client);
        prop_assert_eq!(&result, &repeat);

        // Strictly increasing TransportWarningKind order (and thus unique).
        for pair in result.warnings.windows(2) {
            prop_assert!(pair[0].kind < pair[1].kind);
        }

        let kinds: BTreeSet<TransportWarningKind> =
            result.warnings.iter().map(|warning| warning.kind).collect();

        let expect_polling_latency = !client.carrier.pushes() && decl.latency_class.needs_push();
        let expect_poll_slower = match (client.poll_interval_ms, decl.target_tick_hz) {
            (Some(interval), Some(hz)) if !client.carrier.pushes() => {
                u64::from(interval) * u64::from(hz) > 1000
            }
            _ => false,
        };
        let expect_asymmetric = client.carrier == DeliveryCarrier::Sse
            && decl.latency_class.needs_push()
            && !decl.supports_asymmetric;
        let expect_rtt = match (client.rtt_ms, decl.max_comfortable_rtt_ms) {
            (Some(rtt), Some(comfortable)) => rtt > comfortable,
            _ => false,
        };
        let expect_degraded = decl.degraded_carriers.contains(&client.carrier);
        let expect_below_min = match (client.carrier_tier, decl.min_carrier_tier) {
            (Some(tier), Some(min_tier)) => tier < min_tier,
            _ => false,
        };

        prop_assert_eq!(kinds.contains(&TransportWarningKind::PollingLatency), expect_polling_latency);
        prop_assert_eq!(kinds.contains(&TransportWarningKind::PollSlowerThanTick), expect_poll_slower);
        prop_assert_eq!(kinds.contains(&TransportWarningKind::AsymmetricCarrier), expect_asymmetric);
        prop_assert_eq!(kinds.contains(&TransportWarningKind::RttAboveComfort), expect_rtt);
        prop_assert_eq!(kinds.contains(&TransportWarningKind::DegradedCarrier), expect_degraded);
        prop_assert_eq!(kinds.contains(&TransportWarningKind::BelowMinTier), expect_below_min);

        for warning in &result.warnings {
            prop_assert_eq!(
                warning.blocking,
                warning.kind == TransportWarningKind::BelowMinTier
            );
            if warning.kind == TransportWarningKind::DegradedCarrier {
                if let Some(custom) = &decl.degraded_warning {
                    prop_assert_eq!(&warning.message, custom);
                } else {
                    prop_assert!(warning.message.contains(client.carrier.as_str()));
                }
            }
        }
        prop_assert_eq!(result.blocks(), expect_below_min);
    }

    #[test]
    fn upgrade_hints_obey_non_blocking_trigger_and_capability_filters(
        decl in arb_valid_suitability(),
        client in arb_client_transport(),
    ) {
        let result = transport_preflight(&decl, &client);
        let has_non_blocking_warning = result
            .warnings
            .iter()
            .any(|warning| warning.kind != TransportWarningKind::BelowMinTier);

        if !has_non_blocking_warning {
            prop_assert!(result.upgrade_hints.is_empty());
        } else {
            for &hint in &result.upgrade_hints {
                prop_assert!(hint > client.carrier);
                prop_assert!(hint.pushes());
                prop_assert!(!decl.degraded_carriers.contains(&hint));
                prop_assert!(hint.bidirectional() || decl.supports_asymmetric);
            }
            if decl.preferred_carriers.is_empty() {
                for pair in result.upgrade_hints.windows(2) {
                    prop_assert!(pair[0] > pair[1]);
                }
            } else {
                let expected: Vec<DeliveryCarrier> = decl
                    .preferred_carriers
                    .iter()
                    .copied()
                    .filter(|carrier| *carrier > client.carrier && carrier.pushes())
                    .filter(|carrier| !decl.degraded_carriers.contains(carrier))
                    .filter(|carrier| carrier.bidirectional() || decl.supports_asymmetric)
                    .collect();
                prop_assert_eq!(&result.upgrade_hints, &expected);
            }
        }
    }
}
