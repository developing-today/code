//! Property-based tests for `id_sync::relay_ingest`.
//!
//! Covers `RelayIngestMetrics` saturating totals (`total_received`,
//! `total_refused`), `is_empty()`, basis-point rate bounds and identities
//! (`acceptance_rate_bps`, `refusal_rate_bps`), `delta_since` monotonicity
//! and underflow saturation, `u64::MAX` overflow safety, and
//! `CHAINED_RELAY_ALPN` constant stability.

use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use proptest::prelude::*;

fn arb_metrics(max_val: u64) -> impl Strategy<Value = RelayIngestMetrics> {
    (
        0_u64..=max_val,
        0_u64..=max_val,
        0_u64..=max_val,
        0_u64..=max_val,
        0_u64..=max_val,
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
    fn metrics_totals_and_bps_bounds_hold_for_moderate_values(
        m in arb_metrics(1_000_000_000_u64),
    ) {
        let expected_refused = m.decode_refused + m.boundary_refused + m.gate_refused;
        let expected_total = m.forwarded + m.duplicates + expected_refused;

        prop_assert_eq!(m.total_refused(), expected_refused);
        prop_assert_eq!(m.total_received(), expected_total);
        prop_assert_eq!(m.is_empty(), expected_total == 0);

        let acc = m.acceptance_rate_bps();
        let ref_bps = m.refusal_rate_bps();
        prop_assert!(acc <= 10_000);
        prop_assert!(ref_bps <= 10_000);

        if expected_total == 0 {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(ref_bps, 0);
        } else {
            // Both rates truncate downward, so their sum cannot exceed 10_000 bps.
            prop_assert!(acc + ref_bps <= 10_000);
            if m.duplicates == 0 && expected_refused == 0 {
                prop_assert_eq!(acc, 10_000);
                prop_assert_eq!(ref_bps, 0);
            }
            if m.forwarded == 0 && m.duplicates == 0 {
                prop_assert_eq!(acc, 0);
                prop_assert_eq!(ref_bps, 10_000);
            }
        }
    }

    #[test]
    fn metrics_saturating_totals_and_rates_never_panic_at_u64_extremes(
        m in arb_metrics(u64::MAX),
    ) {
        let refused = m
            .decode_refused
            .saturating_add(m.boundary_refused)
            .saturating_add(m.gate_refused);
        let received = m
            .forwarded
            .saturating_add(m.duplicates)
            .saturating_add(refused);

        prop_assert_eq!(m.total_refused(), refused);
        prop_assert_eq!(m.total_received(), received);
        prop_assert_eq!(m.is_empty(), received == 0);
        prop_assert!(m.acceptance_rate_bps() <= 10_000);
        prop_assert!(m.refusal_rate_bps() <= 10_000);
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
    }

    #[test]
    fn delta_since_satisfies_identity_monotonicity_and_underflow_saturation(
        earlier in arb_metrics(u64::MAX / 2),
        inc in arb_metrics(u64::MAX / 2),
    ) {
        let zero = RelayIngestMetrics::default();
        prop_assert!(zero.is_empty());
        prop_assert_eq!(earlier.delta_since(&zero), earlier);
        prop_assert_eq!(earlier.delta_since(&earlier), zero);

        let later = RelayIngestMetrics {
            forwarded: earlier.forwarded + inc.forwarded,
            duplicates: earlier.duplicates + inc.duplicates,
            decode_refused: earlier.decode_refused + inc.decode_refused,
            boundary_refused: earlier.boundary_refused + inc.boundary_refused,
            gate_refused: earlier.gate_refused + inc.gate_refused,
        };

        prop_assert_eq!(later.delta_since(&earlier), inc);
        // Reversed delta saturates cleanly to zero without underflow.
        prop_assert_eq!(earlier.delta_since(&later), zero);
    }
}
