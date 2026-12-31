//! Property-based audit suite for `id_sync::relay_ingest` (Run 177, Refs #2036, #3796).
//!
//! Covers:
//! - `RelayIngestMetrics` saturating totals (`total_received`, `total_refused`, `is_empty`),
//! - basis-point rate invariants (`acceptance_rate_bps`, `refusal_rate_bps` in `0..=10_000`,
//!   sum `<= 10_000` when non-saturated, exact `10_000` for pure-forward / pure-refusal inputs),
//! - `delta_since` self-subtraction identity, saturating monotonicity, and additive reconstruction,
//! - `CHAINED_RELAY_ALPN` protocol identifier contract.

use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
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

fn arb_bounded_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        0_u64..=1_000_000_u64,
        0_u64..=1_000_000_u64,
        0_u64..=1_000_000_u64,
        0_u64..=1_000_000_u64,
        0_u64..=1_000_000_u64,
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
    fn metrics_totals_and_rates_never_overflow_and_stay_within_basis_points(
        m in arb_metrics(),
    ) {
        let total = m.total_received();
        let refused = m.total_refused();
        let acc_bps = m.acceptance_rate_bps();
        let ref_bps = m.refusal_rate_bps();

        prop_assert_eq!(m.is_empty(), total == 0);
        prop_assert!(refused <= total);
        prop_assert!(acc_bps <= 10_000);
        prop_assert!(ref_bps <= 10_000);

        if total == 0 {
            prop_assert_eq!(acc_bps, 0);
            prop_assert_eq!(ref_bps, 0);
        }
    }

    #[test]
    fn non_saturated_acceptance_and_refusal_rates_sum_at_most_10000(
        m in arb_bounded_metrics(),
    ) {
        let acc_bps = m.acceptance_rate_bps();
        let ref_bps = m.refusal_rate_bps();
        prop_assert!(acc_bps.saturating_add(ref_bps) <= 10_000);

        if m.duplicates == 0 && !m.is_empty() {
            // Integer floor division can lose at most 1 bps per ratio (sum in 9998..=10000).
            prop_assert!(acc_bps.saturating_add(ref_bps) >= 9_998);
        }
    }

    #[test]
    fn pure_forwarded_or_pure_refused_yields_exact_10000_bps(
        count in 1_u64..=u64::MAX,
    ) {
        let all_fwd = RelayIngestMetrics {
            forwarded: count,
            ..RelayIngestMetrics::default()
        };
        prop_assert_eq!(all_fwd.acceptance_rate_bps(), 10_000);
        prop_assert_eq!(all_fwd.refusal_rate_bps(), 0);

        let all_ref = RelayIngestMetrics {
            gate_refused: count,
            ..RelayIngestMetrics::default()
        };
        prop_assert_eq!(all_ref.acceptance_rate_bps(), 0);
        prop_assert_eq!(all_ref.refusal_rate_bps(), 10_000);
    }

    #[test]
    fn delta_since_satisfies_identity_and_additive_window_reconstruction(
        base in arb_bounded_metrics(),
        inc in arb_bounded_metrics(),
    ) {
        // Self-delta is always empty.
        let zero = base.delta_since(&base);
        prop_assert!(zero.is_empty());
        prop_assert_eq!(zero, RelayIngestMetrics::default());

        // Windowed delta recovers exact non-negative increments.
        let later = RelayIngestMetrics {
            forwarded: base.forwarded.saturating_add(inc.forwarded),
            duplicates: base.duplicates.saturating_add(inc.duplicates),
            decode_refused: base.decode_refused.saturating_add(inc.decode_refused),
            boundary_refused: base.boundary_refused.saturating_add(inc.boundary_refused),
            gate_refused: base.gate_refused.saturating_add(inc.gate_refused),
        };
        prop_assert_eq!(later.delta_since(&base), inc);

        // Reverse delta saturates to zero (never underflows).
        prop_assert!(base.delta_since(&later).is_empty());
    }
}

#[test]
fn chained_relay_alpn_and_default_metrics_match_contract() -> Result<(), String> {
    if CHAINED_RELAY_ALPN != b"/id-chained-relay/1" {
        return Err(format!(
            "unexpected CHAINED_RELAY_ALPN: {CHAINED_RELAY_ALPN:?}"
        ));
    }
    let empty = RelayIngestMetrics::default();
    if !empty.is_empty()
        || empty.total_received() != 0
        || empty.total_refused() != 0
        || empty.acceptance_rate_bps() != 0
        || empty.refusal_rate_bps() != 0
    {
        return Err("default RelayIngestMetrics must be empty with zero rates".to_owned());
    }
    Ok(())
}
