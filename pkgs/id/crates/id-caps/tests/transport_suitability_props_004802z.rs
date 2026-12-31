#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Complementary property-based tests for `id_caps::transport_suitability`
//! covering wire bijection, exact u64 poll-vs-tick thresholds at u32::MAX,
//! degraded duplicate/whitespace/Unicode-char validation boundaries,
//! custom vs default degraded warnings, asymmetric SSE semantics, and
//! preferred-carrier upgrade hint ordering.
//!
//! ABI drift-audit scope (Run 219, 2026-12-31T08:32:16Z):
//! Pure Rust property-based test suite exercising `id_caps::transport_suitability`
//! wire bijection, threshold boundaries, and carrier hints; defines no `extern "C"`
//! FFI exports, host shims, or Roc platform bindings. Audited against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`: zero ABI drift observed.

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

fn arb_distinct_carriers() -> impl Strategy<Value = Vec<DeliveryCarrier>> {
    prop::collection::vec(arb_carrier(), 0..=4).prop_map(|raw| {
        let mut out = Vec::new();
        for c in raw {
            if !out.contains(&c) {
                out.push(c);
            }
        }
        out
    })
}

fn base_suitability(latency_class: LatencyClass) -> TransportSuitability {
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
    fn delivery_carrier_best_first_ordering_and_wire_bijection(
        a in arb_carrier(),
        b in arb_carrier(),
    ) {
        // BEST_FIRST is strictly descending under Ord.
        for pair in DeliveryCarrier::BEST_FIRST.windows(2) {
            prop_assert!(pair[0] > pair[1]);
        }

        // Display equals as_str() and JSON round-trip matches quoted wire form.
        for carrier in [a, b] {
            prop_assert_eq!(carrier.to_string(), carrier.as_str());
            let Ok(json) = serde_json::to_string(&carrier) else {
                return Err(TestCaseError::fail("DeliveryCarrier JSON serialize failed"));
            };
            let expected_json = format!("\"{}\"", carrier.as_str());
            prop_assert_eq!(json.as_str(), expected_json.as_str());
            let Ok(decoded) = serde_json::from_str::<DeliveryCarrier>(&json) else {
                return Err(TestCaseError::fail("DeliveryCarrier JSON deserialize failed"));
            };
            prop_assert_eq!(decoded, carrier);
        }

        // pushes() and bidirectional() are monotone with respect to Ord.
        if a <= b {
            if a.pushes() {
                prop_assert!(b.pushes());
            }
            if a.bidirectional() {
                prop_assert!(b.bidirectional());
            }
        }
    }

    #[test]
    fn poll_slower_than_tick_exact_u64_threshold_without_overflow(
        carrier in arb_carrier(),
        interval in prop_oneof![
            0_u32..=2_000,
            Just(u32::MAX),
            (u32::MAX - 10)..=u32::MAX,
        ],
        hz in prop_oneof![
            1_u32..=MAX_TICK_HZ,
            Just(u32::MAX),
        ],
    ) {
        let mut decl = base_suitability(LatencyClass::Realtime);
        decl.target_tick_hz = Some(hz);

        let client = ClientTransport {
            carrier,
            poll_interval_ms: Some(interval),
            rtt_ms: None,
            carrier_tier: None,
        };

        let report = transport_preflight(&decl, &client);
        let has_slow = report
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollSlowerThanTick);
        let expected = !carrier.pushes() && u64::from(interval) * u64::from(hz) > 1000;
        prop_assert_eq!(has_slow, expected);
    }

    #[test]
    fn validate_boundaries_unicode_chars_whitespace_controls_and_duplicate_degraded(
        latency in arb_latency_class(),
        dup in arb_carrier(),
        spaces in 0_usize..=16,
        ctrl_code in prop_oneof![0_u8..=0x1f_u8, Just(0x7f_u8)],
        char_len in 1_usize..=MAX_WARNING_CHARS,
    ) {
        // Exact upper boundaries succeed (tick omitted for Async).
        let mut valid = base_suitability(latency);
        if latency != LatencyClass::Async {
            valid.target_tick_hz = Some(MAX_TICK_HZ);
        }
        valid.max_comfortable_rtt_ms = Some(MAX_COMFORTABLE_RTT_MS);
        valid.min_carrier_tier = Some(MAX_CARRIER_TIER);
        // Multi-byte Unicode char ('é' = 2 UTF-8 bytes) up to MAX_WARNING_CHARS chars is valid.
        valid.degraded_warning = Some("é".repeat(char_len));
        prop_assert!(valid.validate().is_ok());

        // MAX_WARNING_CHARS + 1 Unicode chars is rejected.
        let mut overlong = valid.clone();
        overlong.degraded_warning = Some("é".repeat(MAX_WARNING_CHARS + 1));
        prop_assert!(overlong.validate().is_err());

        // Whitespace-only warning is rejected.
        let mut ws_only = valid.clone();
        ws_only.degraded_warning = Some(" ".repeat(spaces));
        prop_assert!(ws_only.validate().is_err());

        // Any ASCII control character in warning is rejected.
        let mut ctrl_warn = valid.clone();
        ctrl_warn.degraded_warning = Some(format!("ok{}end", char::from(ctrl_code)));
        prop_assert!(ctrl_warn.validate().is_err());

        // Duplicate entry in degraded_carriers is rejected.
        let mut dup_deg = valid;
        dup_deg.degraded_carriers = vec![dup, dup];
        prop_assert!(dup_deg.validate().is_err());
    }

    #[test]
    fn degraded_warning_text_and_asymmetric_sse_exact_semantics(
        latency in arb_latency_class(),
        carrier in arb_carrier(),
        supports_asymmetric in any::<bool>(),
        custom_msg in prop::option::of("[A-Za-z0-9][A-Za-z0-9 .,_-]{0,40}"),
    ) {
        let mut decl = base_suitability(latency);
        decl.supports_asymmetric = supports_asymmetric;
        decl.degraded_carriers = vec![carrier];
        decl.degraded_warning = custom_msg.clone();

        let client = ClientTransport {
            carrier,
            poll_interval_ms: None,
            rtt_ms: None,
            carrier_tier: None,
        };
        let report = transport_preflight(&decl, &client);

        let deg_warning = report
            .warnings
            .iter()
            .find(|w| w.kind == TransportWarningKind::DegradedCarrier);
        prop_assert!(deg_warning.is_some());
        if let Some(w) = deg_warning {
            match &custom_msg {
                Some(expected) => prop_assert_eq!(w.message.as_str(), expected.as_str()),
                None => prop_assert!(w.message.contains(carrier.as_str())),
            }
            prop_assert!(!w.blocking);
        }

        let has_asym = report
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::AsymmetricCarrier);
        let expected_asym =
            carrier == DeliveryCarrier::Sse && latency.needs_push() && !supports_asymmetric;
        prop_assert_eq!(has_asym, expected_asym);
    }

    #[test]
    fn upgrade_hints_preserve_preferred_order_and_empty_when_only_below_min_tier(
        preferred in arb_distinct_carriers(),
        supports_asymmetric in any::<bool>(),
        min_tier in 1_u8..=MAX_CARRIER_TIER,
        carrier in arb_carrier(),
    ) {
        // Case A: BelowMinTier is the ONLY warning -> upgrade_hints must be empty.
        let mut tier_only = base_suitability(LatencyClass::Async);
        tier_only.min_carrier_tier = Some(min_tier);
        tier_only.preferred_carriers = preferred.clone();
        tier_only.supports_asymmetric = supports_asymmetric;

        let blocked_client = ClientTransport {
            carrier,
            poll_interval_ms: None,
            rtt_ms: None,
            carrier_tier: Some(min_tier - 1),
        };
        let blocked_report = transport_preflight(&tier_only, &blocked_client);
        prop_assert!(blocked_report.blocks());
        prop_assert_eq!(blocked_report.warnings.len(), 1);
        prop_assert_eq!(
            blocked_report.warnings[0].kind,
            TransportWarningKind::BelowMinTier
        );
        prop_assert!(blocked_report.upgrade_hints.is_empty());

        // Case B: Advisory warning triggers upgrade hints in declared preferred order
        // (or BEST_FIRST descending order when preferred_carriers is empty).
        let mut advisory = base_suitability(LatencyClass::Realtime);
        advisory.preferred_carriers = preferred.clone();
        advisory.supports_asymmetric = supports_asymmetric;

        let poll_client = ClientTransport {
            carrier: DeliveryCarrier::Poll,
            poll_interval_ms: None,
            rtt_ms: None,
            carrier_tier: None,
        };
        let adv_report = transport_preflight(&advisory, &poll_client);
        if preferred.is_empty() {
            for pair in adv_report.upgrade_hints.windows(2) {
                prop_assert!(pair[0] > pair[1]);
            }
        } else {
            // Every hint must appear in `preferred` in the same relative order.
            let mut cursor = 0_usize;
            for hint in &adv_report.upgrade_hints {
                let mut found = None;
                for (i, pref) in preferred.iter().enumerate().skip(cursor) {
                    if pref == hint {
                        found = Some(i);
                        break;
                    }
                }
                prop_assert!(found.is_some());
                if let Some(pos) = found {
                    cursor = pos + 1;
                }
            }
        }
    }
}
