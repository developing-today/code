//! Property-based tests for `id_sync::relay_ingest` (Crate Audit 1A, run 20261228-091542).
//!
//! Covers `RelayIngestMetrics` saturating totals, empty predicate, basis-point
//! acceptance/refusal rate bounds and extreme-value overflow safety, `delta_since`
//! monotonicity/underflow clamping, and `CHAINED_RELAY_ALPN` stability.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use proptest::prelude::*;

fn arb_metrics_full() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
    )
        .prop_map(
            |(forwarded, duplicates, decode_refused, boundary_refused, gate_refused)| {
                RelayIngestMetrics {
                    forwarded,
                    duplicates,
                    decode_refused,
                    boundary_refused,
                    gate_refused,
                }
            },
        )
}

fn arb_metrics_bounded(max_val: u64) -> impl Strategy<Value = RelayIngestMetrics> {
    (
        0u64..=max_val,
        0u64..=max_val,
        0u64..=max_val,
        0u64..=max_val,
        0u64..=max_val,
    )
        .prop_map(
            |(forwarded, duplicates, decode_refused, boundary_refused, gate_refused)| {
                RelayIngestMetrics {
                    forwarded,
                    duplicates,
                    decode_refused,
                    boundary_refused,
                    gate_refused,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn totals_and_rates_never_overflow_and_stay_within_bounds(m in arb_metrics_full()) {
        let total = m.total_received();
        let refused = m.total_refused();

        prop_assert!(refused <= total);
        prop_assert_eq!(m.is_empty(), total == 0);
        prop_assert!(m.acceptance_rate_bps() <= 10_000);
        prop_assert!(m.refusal_rate_bps() <= 10_000);

        if m.is_empty() {
            prop_assert_eq!(m.acceptance_rate_bps(), 0);
            prop_assert_eq!(m.refusal_rate_bps(), 0);
        }
    }

    #[test]
    fn exact_totals_and_rate_conservation_for_non_saturating_counts(
        m in arb_metrics_bounded(1_000_000_000),
    ) {
        let expected_refused = m.decode_refused + m.boundary_refused + m.gate_refused;
        let expected_total = m.forwarded + m.duplicates + expected_refused;

        prop_assert_eq!(m.total_refused(), expected_refused);
        prop_assert_eq!(m.total_received(), expected_total);

        if expected_total > 0 {
            let acc = m.acceptance_rate_bps();
            let rej = m.refusal_rate_bps();
            prop_assert!(acc + rej <= 10_000);
            if m.duplicates == 0 {
                // Integer floor division of two complementary fractions sums to 9_999 or 10_000.
                prop_assert!(acc + rej >= 9_999);
            }
        }
    }

    #[test]
    fn pure_category_rates_hit_exact_extremes(n in 1u64..=u64::MAX) {
        let all_forwarded = RelayIngestMetrics {
            forwarded: n,
            ..RelayIngestMetrics::default()
        };
        prop_assert_eq!(all_forwarded.acceptance_rate_bps(), 10_000);
        prop_assert_eq!(all_forwarded.refusal_rate_bps(), 0);

        let all_duplicates = RelayIngestMetrics {
            duplicates: n,
            ..RelayIngestMetrics::default()
        };
        prop_assert_eq!(all_duplicates.acceptance_rate_bps(), 0);
        prop_assert_eq!(all_duplicates.refusal_rate_bps(), 0);

        let all_decode_refused = RelayIngestMetrics {
            decode_refused: n,
            ..RelayIngestMetrics::default()
        };
        prop_assert_eq!(all_decode_refused.acceptance_rate_bps(), 0);
        prop_assert_eq!(all_decode_refused.refusal_rate_bps(), 10_000);
    }

    #[test]
    fn delta_since_satisfies_identity_additivity_and_underflow_clamping(
        base in arb_metrics_bounded(1_000_000_000),
        inc in arb_metrics_bounded(1_000_000_000),
        arbitrary_earlier in arb_metrics_full(),
    ) {
        // Self-delta is empty; delta from zero is identity.
        let zero = RelayIngestMetrics::default();
        prop_assert_eq!(base.delta_since(&base), zero);
        prop_assert!(base.delta_since(&base).is_empty());
        prop_assert_eq!(base.delta_since(&zero), base);

        // Monotonic additivity: (base + inc) - base == inc.
        let later = RelayIngestMetrics {
            forwarded: base.forwarded + inc.forwarded,
            duplicates: base.duplicates + inc.duplicates,
            decode_refused: base.decode_refused + inc.decode_refused,
            boundary_refused: base.boundary_refused + inc.boundary_refused,
            gate_refused: base.gate_refused + inc.gate_refused,
        };
        prop_assert_eq!(later.delta_since(&base), inc);

        // Underflow / counter-reset safety across arbitrary u64 values.
        let clamped = base.delta_since(&arbitrary_earlier);
        prop_assert_eq!(clamped.forwarded, base.forwarded.saturating_sub(arbitrary_earlier.forwarded));
        prop_assert_eq!(clamped.duplicates, base.duplicates.saturating_sub(arbitrary_earlier.duplicates));
        prop_assert_eq!(clamped.decode_refused, base.decode_refused.saturating_sub(arbitrary_earlier.decode_refused));
        prop_assert_eq!(clamped.boundary_refused, base.boundary_refused.saturating_sub(arbitrary_earlier.boundary_refused));
        prop_assert_eq!(clamped.gate_refused, base.gate_refused.saturating_sub(arbitrary_earlier.gate_refused));
    }
}

#[test]
fn relay_alpn_and_u64_max_saturation() {
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

    let maxed = RelayIngestMetrics {
        forwarded: u64::MAX,
        duplicates: u64::MAX,
        decode_refused: u64::MAX,
        boundary_refused: u64::MAX,
        gate_refused: u64::MAX,
    };
    assert_eq!(maxed.total_received(), u64::MAX);
    assert_eq!(maxed.total_refused(), u64::MAX);
    assert!(!maxed.is_empty());
    assert!(maxed.acceptance_rate_bps() <= 10_000);
    assert!(maxed.refusal_rate_bps() <= 10_000);
}
