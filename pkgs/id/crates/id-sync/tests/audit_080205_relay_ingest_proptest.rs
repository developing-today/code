//! Property-based tests for `id_sync::relay_ingest` metrics saturation,
//! basis-point rate bounds, windowed deltas, and ALPN constants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use proptest::prelude::*;

fn arb_u64_edge() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        Just(1_u64),
        Just(u64::MAX / 2),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn arb_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        arb_u64_edge(),
        arb_u64_edge(),
        arb_u64_edge(),
        arb_u64_edge(),
        arb_u64_edge(),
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
    /// Totals saturate cleanly without overflow, `is_empty` matches zero
    /// received frames, and acceptance/refusal basis-point rates stay within
    /// `0..=10_000` with their sum never exceeding `10_000`.
    #[test]
    fn metrics_totals_and_rates_satisfy_bounds_without_overflow(m in arb_metrics()) {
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

        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();
        prop_assert!(acc <= 10_000);
        prop_assert!(rej <= 10_000);

        if expected_total == 0 {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 0);
        } else {
            // When the sum does not saturate u64::MAX, acceptance + refusal <= 10_000.
            let exact_total = u128::from(m.forwarded)
                + u128::from(m.duplicates)
                + u128::from(m.decode_refused)
                + u128::from(m.boundary_refused)
                + u128::from(m.gate_refused);
            if exact_total <= u128::from(u64::MAX) {
                prop_assert!(acc + rej <= 10_000);
            }
        }
    }

    /// Purely forwarded snapshots report 10_000 bps acceptance and 0 bps
    /// refusal; purely refused snapshots report 0 bps acceptance and
    /// 10_000 bps refusal.
    #[test]
    fn pure_forwarded_and_pure_refused_hit_exact_extremes(
        count in 1_u64..=u64::MAX,
    ) {
        let all_fwd = RelayIngestMetrics {
            forwarded: count,
            ..RelayIngestMetrics::default()
        };
        prop_assert!(!all_fwd.is_empty());
        prop_assert_eq!(all_fwd.acceptance_rate_bps(), 10_000);
        prop_assert_eq!(all_fwd.refusal_rate_bps(), 0);

        let all_refused = RelayIngestMetrics {
            gate_refused: count,
            ..RelayIngestMetrics::default()
        };
        prop_assert!(!all_refused.is_empty());
        prop_assert_eq!(all_refused.acceptance_rate_bps(), 0);
        prop_assert_eq!(all_refused.refusal_rate_bps(), 10_000);
    }

    /// `delta_since` performs per-counter saturating subtraction, yields an
    /// empty snapshot against itself, and recovers exact non-saturating
    /// increments.
    #[test]
    fn delta_since_is_saturating_and_recovers_exact_increments(
        earlier in arb_metrics(),
        later in arb_metrics(),
    ) {
        prop_assert_eq!(earlier.delta_since(&earlier), RelayIngestMetrics::default());

        let d = later.delta_since(&earlier);
        prop_assert_eq!(d.forwarded, later.forwarded.saturating_sub(earlier.forwarded));
        prop_assert_eq!(d.duplicates, later.duplicates.saturating_sub(earlier.duplicates));
        prop_assert_eq!(
            d.decode_refused,
            later.decode_refused.saturating_sub(earlier.decode_refused)
        );
        prop_assert_eq!(
            d.boundary_refused,
            later.boundary_refused.saturating_sub(earlier.boundary_refused)
        );
        prop_assert_eq!(
            d.gate_refused,
            later.gate_refused.saturating_sub(earlier.gate_refused)
        );

        let bumped = RelayIngestMetrics {
            forwarded: earlier.forwarded.saturating_add(1),
            duplicates: earlier.duplicates.saturating_add(2),
            decode_refused: earlier.decode_refused.saturating_add(3),
            boundary_refused: earlier.boundary_refused.saturating_add(4),
            gate_refused: earlier.gate_refused.saturating_add(5),
        };
        let step = bumped.delta_since(&earlier);
        if earlier.forwarded <= u64::MAX - 1 {
            prop_assert_eq!(step.forwarded, 1);
        }
        if earlier.duplicates <= u64::MAX - 2 {
            prop_assert_eq!(step.duplicates, 2);
        }
        if earlier.decode_refused <= u64::MAX - 3 {
            prop_assert_eq!(step.decode_refused, 3);
        }
        if earlier.boundary_refused <= u64::MAX - 4 {
            prop_assert_eq!(step.boundary_refused, 4);
        }
        if earlier.gate_refused <= u64::MAX - 5 {
            prop_assert_eq!(step.gate_refused, 5);
        }
    }
}

#[test]
fn alpn_and_default_metrics_contract() {
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
    let empty = RelayIngestMetrics::default();
    assert!(empty.is_empty());
    assert_eq!(empty.total_received(), 0);
    assert_eq!(empty.total_refused(), 0);
    assert_eq!(empty.acceptance_rate_bps(), 0);
    assert_eq!(empty.refusal_rate_bps(), 0);
}
