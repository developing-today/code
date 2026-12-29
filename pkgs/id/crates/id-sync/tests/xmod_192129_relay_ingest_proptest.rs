//! Property-based tests for `id_sync::relay_ingest`.
//!
//! Exercises `CHAINED_RELAY_ALPN` and `RelayIngestMetrics` saturating totals,
//! `is_empty`, basis-point acceptance/refusal rate bounds and monotonicity,
//! saturation safety at `u64::MAX`, and `delta_since` algebraic identities.

use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use proptest::prelude::*;

fn arb_extreme_u64() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        1_u64..=10_000_u64,
        Just(u64::MAX / 2),
        Just(u64::MAX - 1),
        Just(u64::MAX),
    ]
}

fn arb_extreme_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        arb_extreme_u64(),
        arb_extreme_u64(),
        arb_extreme_u64(),
        arb_extreme_u64(),
        arb_extreme_u64(),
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

fn arb_bounded_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        0_u64..=1_000_000_000_u64,
        0_u64..=1_000_000_000_u64,
        0_u64..=1_000_000_000_u64,
        0_u64..=1_000_000_000_u64,
        0_u64..=1_000_000_000_u64,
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

#[test]
fn chained_relay_alpn_and_default_metrics_invariants() {
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
    let empty = RelayIngestMetrics::default();
    assert!(empty.is_empty());
    assert_eq!(empty.total_received(), 0);
    assert_eq!(empty.total_refused(), 0);
    assert_eq!(empty.acceptance_rate_bps(), 0);
    assert_eq!(empty.refusal_rate_bps(), 0);
}

proptest! {
    #[test]
    fn totals_saturate_cleanly_and_match_is_empty(m in arb_extreme_metrics()) {
        let expected_refused = m
            .decode_refused
            .saturating_add(m.boundary_refused)
            .saturating_add(m.gate_refused);
        let expected_total = m
            .forwarded
            .saturating_add(m.duplicates)
            .saturating_add(expected_refused);

        prop_assert_eq!(m.total_refused(), expected_refused);
        prop_assert_eq!(m.total_received(), expected_total);
        prop_assert_eq!(m.is_empty(), expected_total == 0);
        prop_assert!(m.total_refused() <= m.total_received());
        prop_assert!(m.acceptance_rate_bps() <= 10_000);
        prop_assert!(m.refusal_rate_bps() <= 10_000);
        if m.is_empty() {
            prop_assert_eq!(m.acceptance_rate_bps(), 0);
            prop_assert_eq!(m.refusal_rate_bps(), 0);
        }
    }

    #[test]
    fn unsaturated_rates_respect_bps_budget_and_pure_extremes(m in arb_bounded_metrics()) {
        let acc = m.acceptance_rate_bps();
        let ref_bps = m.refusal_rate_bps();
        prop_assert!(acc.saturating_add(ref_bps) <= 10_000);

        if m.duplicates == 0 && !m.is_empty() {
            // Two floored integer divisions sum to either 9_999 or 10_000.
            let sum = acc.saturating_add(ref_bps);
            prop_assert!((9_999..=10_000).contains(&sum));
        }

        if m.forwarded > 0 && m.duplicates == 0 && m.total_refused() == 0 {
            prop_assert_eq!(acc, 10_000);
            prop_assert_eq!(ref_bps, 0);
        }
        if m.total_refused() > 0 && m.forwarded == 0 && m.duplicates == 0 {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(ref_bps, 10_000);
        }
    }

    #[test]
    fn delta_since_satisfies_identity_self_zero_and_additivity(
        base in arb_bounded_metrics(),
        delta in arb_bounded_metrics(),
        other in arb_extreme_metrics(),
    ) {
        // Self-delta is always empty/zero.
        prop_assert_eq!(other.delta_since(&other), RelayIngestMetrics::default());
        prop_assert!(other.delta_since(&other).is_empty());

        // Delta from default is identity.
        prop_assert_eq!(other.delta_since(&RelayIngestMetrics::default()), other);

        // Component-wise non-saturating addition round-trips through delta_since.
        let later = RelayIngestMetrics {
            forwarded: base.forwarded.saturating_add(delta.forwarded),
            duplicates: base.duplicates.saturating_add(delta.duplicates),
            decode_refused: base.decode_refused.saturating_add(delta.decode_refused),
            boundary_refused: base.boundary_refused.saturating_add(delta.boundary_refused),
            gate_refused: base.gate_refused.saturating_add(delta.gate_refused),
        };
        prop_assert_eq!(later.delta_since(&base), delta);

        // Reversed order saturates to zero without underflow.
        prop_assert!(base.delta_since(&later).is_empty());
    }

    #[test]
    fn rates_are_monotonic_in_own_numerator_and_antitonic_in_opposing_counters(
        base in arb_bounded_metrics(),
        extra_fwd in 0_u64..=1_000_000_u64,
        extra_ref in 0_u64..=1_000_000_u64,
    ) {
        let mut more_fwd = base;
        more_fwd.forwarded = more_fwd.forwarded.saturating_add(extra_fwd);
        prop_assert!(more_fwd.acceptance_rate_bps() >= base.acceptance_rate_bps());
        prop_assert!(more_fwd.refusal_rate_bps() <= base.refusal_rate_bps());

        let mut more_ref = base;
        more_ref.gate_refused = more_ref.gate_refused.saturating_add(extra_ref);
        prop_assert!(more_ref.refusal_rate_bps() >= base.refusal_rate_bps());
        prop_assert!(more_ref.acceptance_rate_bps() <= base.acceptance_rate_bps());
    }

    #[test]
    fn metrics_copy_eq_and_debug_are_consistent(m in arb_extreme_metrics()) {
        let copied = m;
        prop_assert_eq!(copied, m);
        let debug_str = format!("{m:?}");
        prop_assert!(debug_str.contains("RelayIngestMetrics"));
    }
}
