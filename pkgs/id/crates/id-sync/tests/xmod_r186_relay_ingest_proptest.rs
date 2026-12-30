//! Property-based tests for `id_sync::relay_ingest::RelayIngestMetrics`
//! saturating totals, basis-point acceptance/refusal rate bounds, and
//! windowed `delta_since` monotonicity invariants.
//!
//! Producer batch: `gemini-id-sync-audit-r186` (`Refs #2036, #3796`).

use id_sync::relay_ingest::RelayIngestMetrics;
use proptest::prelude::*;

fn arb_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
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

fn arb_small_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        0u64..1_000_000u64,
        0u64..1_000_000u64,
        0u64..1_000_000u64,
        0u64..1_000_000u64,
        0u64..1_000_000u64,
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
    #[test]
    fn metrics_totals_and_is_empty_saturate_cleanly(m in arb_metrics()) {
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
        prop_assert_eq!(
            m.is_empty(),
            m.forwarded == 0
                && m.duplicates == 0
                && m.decode_refused == 0
                && m.boundary_refused == 0
                && m.gate_refused == 0
        );
    }

    #[test]
    fn metrics_bps_rates_are_bounded_and_exact_at_extremes(m in arb_small_metrics()) {
        let acc = m.acceptance_rate_bps();
        let refu = m.refusal_rate_bps();
        prop_assert!(acc <= 10_000);
        prop_assert!(refu <= 10_000);
        prop_assert!(acc + refu <= 10_000);

        if m.is_empty() {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(refu, 0);
        }

        if m.forwarded > 0 && m.duplicates == 0 && m.total_refused() == 0 {
            prop_assert_eq!(acc, 10_000);
            prop_assert_eq!(refu, 0);
        }

        if m.forwarded == 0 && m.duplicates == 0 && m.total_refused() > 0 {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(refu, 10_000);
        }
    }

    #[test]
    fn metrics_delta_since_identity_and_additivity(
        earlier in arb_small_metrics(),
        inc in arb_small_metrics(),
    ) {
        let zero = RelayIngestMetrics::default();
        prop_assert_eq!(earlier.delta_since(&earlier), zero);
        prop_assert_eq!(earlier.delta_since(&zero), earlier);
        prop_assert_eq!(zero.delta_since(&earlier), zero);

        let later = RelayIngestMetrics {
            forwarded: earlier.forwarded + inc.forwarded,
            duplicates: earlier.duplicates + inc.duplicates,
            decode_refused: earlier.decode_refused + inc.decode_refused,
            boundary_refused: earlier.boundary_refused + inc.boundary_refused,
            gate_refused: earlier.gate_refused + inc.gate_refused,
        };
        prop_assert_eq!(later.delta_since(&earlier), inc);
        prop_assert_eq!(earlier.delta_since(&later), zero);
    }
}
