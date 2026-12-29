//! Property-based tests for `id_sync::relay_ingest`.
//!
//! Covers `RelayIngestMetrics` saturating total accounting, `is_empty`, basis-point
//! rate bounds (`acceptance_rate_bps`, `refusal_rate_bps`), `delta_since` saturating
//! windowed diffs and monotonicity, and `CHAINED_RELAY_ALPN` protocol identifier.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use proptest::prelude::*;

fn arb_metrics(max: u64) -> impl Strategy<Value = RelayIngestMetrics> {
    (0..=max, 0..=max, 0..=max, 0..=max, 0..=max).prop_map(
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
    #[test]
    fn metrics_totals_and_bps_invariants_hold_for_bounded_counts(
        m in arb_metrics(1_000_000)
    ) {
        prop_assert!(!CHAINED_RELAY_ALPN.is_empty());

        let refused = m.decode_refused + m.boundary_refused + m.gate_refused;
        let total = m.forwarded + m.duplicates + refused;
        prop_assert_eq!(m.total_refused(), refused);
        prop_assert_eq!(m.total_received(), total);
        prop_assert_eq!(m.is_empty(), total == 0);

        let acc_bps = m.acceptance_rate_bps();
        let ref_bps = m.refusal_rate_bps();
        prop_assert!(acc_bps <= 10_000);
        prop_assert!(ref_bps <= 10_000);
        prop_assert!(acc_bps + ref_bps <= 10_000);

        if total == 0 {
            prop_assert_eq!(acc_bps, 0);
            prop_assert_eq!(ref_bps, 0);
        }
        if m.forwarded == total && total > 0 {
            prop_assert_eq!(acc_bps, 10_000);
            prop_assert_eq!(ref_bps, 0);
        }
        if refused == total && total > 0 {
            prop_assert_eq!(ref_bps, 10_000);
            prop_assert_eq!(acc_bps, 0);
        }
    }

    #[test]
    fn metrics_saturate_cleanly_at_u64_max_without_overflow(
        m in arb_metrics(u64::MAX)
    ) {
        let _ = m.total_refused();
        let _ = m.total_received();
        prop_assert!(m.acceptance_rate_bps() <= 10_000);
        prop_assert!(m.refusal_rate_bps() <= 10_000);
    }

    #[test]
    fn delta_since_is_reflexive_zero_and_additive_for_monotonic_snapshots(
        a in arb_metrics(100_000),
        inc in arb_metrics(100_000)
    ) {
        // Self-delta is always empty.
        let zero = a.delta_since(&a);
        prop_assert!(zero.is_empty());
        prop_assert_eq!(zero, RelayIngestMetrics::default());

        let b = RelayIngestMetrics {
            forwarded: a.forwarded + inc.forwarded,
            duplicates: a.duplicates + inc.duplicates,
            decode_refused: a.decode_refused + inc.decode_refused,
            boundary_refused: a.boundary_refused + inc.boundary_refused,
            gate_refused: a.gate_refused + inc.gate_refused,
        };
        prop_assert_eq!(b.delta_since(&a), inc);
        // Reversed delta saturates at zero.
        prop_assert!(a.delta_since(&b).is_empty());
    }
}
