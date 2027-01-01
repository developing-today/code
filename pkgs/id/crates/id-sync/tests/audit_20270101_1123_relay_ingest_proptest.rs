//! Property-based tests for `id_sync::relay_ingest` (`CHAINED_RELAY_ALPN`
//! and `RelayIngestMetrics` saturating totals, basis-point rates, and
//! windowed `delta_since` invariants).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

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

#[test]
fn alpn_and_default_metrics_contract() {
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

    let empty = RelayIngestMetrics::default();
    assert!(empty.is_empty());
    assert_eq!(empty.total_received(), 0);
    assert_eq!(empty.total_refused(), 0);
    assert_eq!(empty.acceptance_rate_bps(), 0);
    assert_eq!(empty.refusal_rate_bps(), 0);
    assert_eq!(empty.delta_since(&empty), empty);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn totals_saturate_and_never_panic_or_wrap(m in arb_metrics()) {
        let refused = m.total_refused();
        let received = m.total_received();
        let expected_refused = m
            .decode_refused
            .saturating_add(m.boundary_refused)
            .saturating_add(m.gate_refused);
        let expected_received = m
            .forwarded
            .saturating_add(m.duplicates)
            .saturating_add(expected_refused);

        prop_assert_eq!(refused, expected_refused);
        prop_assert_eq!(received, expected_received);
        prop_assert_eq!(m.is_empty(), received == 0);
        prop_assert!(received >= m.forwarded);
        prop_assert!(received >= m.duplicates);
        prop_assert!(received >= refused);
    }

    #[test]
    fn basis_point_rates_are_bounded_and_consistent(m in arb_metrics()) {
        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();

        prop_assert!(acc <= 10_000);
        prop_assert!(rej <= 10_000);

        // Exact oracle: each rate is the floor share of the
        // *saturating* total. Once the true total passes u64::MAX the
        // denominator stops growing, so both shares can reach 10_000
        // at once (see delta_since_boundary_max_values) and their sum
        // is bounded by 20_000, not 10_000.
        let total = m.total_received();
        let expected_acc = if total == 0 {
            0
        } else {
            u32::try_from((u128::from(m.forwarded) * 10_000) / u128::from(total))
                .unwrap_or(10_000)
        };
        let expected_rej = if total == 0 {
            0
        } else {
            u32::try_from((u128::from(m.total_refused()) * 10_000) / u128::from(total))
                .unwrap_or(10_000)
        };
        prop_assert_eq!(acc, expected_acc);
        prop_assert_eq!(rej, expected_rej);
        prop_assert!(acc + rej <= 20_000);

        if m.is_empty() {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 0);
        } else {
            // Without saturation the denominator is the true total, so
            // integer floor division keeps the sum of shares <= 10_000.
            let true_total = u128::from(m.forwarded)
                + u128::from(m.duplicates)
                + u128::from(m.decode_refused)
                + u128::from(m.boundary_refused)
                + u128::from(m.gate_refused);
            if true_total <= u128::from(u64::MAX) {
                prop_assert!(acc + rej <= 10_000);
            }
            if m.duplicates == 0 && m.total_refused() == 0 {
                prop_assert_eq!(acc, 10_000);
                prop_assert_eq!(rej, 0);
            }
            if m.forwarded == 0 && m.duplicates == 0 {
                prop_assert_eq!(rej, 10_000);
                prop_assert_eq!(acc, 0);
            }
        }
    }

    #[test]
    fn delta_since_is_saturating_and_recovers_increments(
        base in arb_metrics(),
        df in 0u64..100_000u64,
        dd in 0u64..100_000u64,
        ddec in 0u64..100_000u64,
        dbnd in 0u64..100_000u64,
        dgate in 0u64..100_000u64,
    ) {
        prop_assert_eq!(base.delta_since(&base), RelayIngestMetrics::default());

        let later = RelayIngestMetrics {
            forwarded: base.forwarded.saturating_add(df),
            duplicates: base.duplicates.saturating_add(dd),
            decode_refused: base.decode_refused.saturating_add(ddec),
            boundary_refused: base.boundary_refused.saturating_add(dbnd),
            gate_refused: base.gate_refused.saturating_add(dgate),
        };
        let delta = later.delta_since(&base);

        // When base + inc did not saturate, delta recovers the exact increment.
        if base.forwarded.checked_add(df).is_some() {
            prop_assert_eq!(delta.forwarded, df);
        }
        if base.duplicates.checked_add(dd).is_some() {
            prop_assert_eq!(delta.duplicates, dd);
        }
        if base.decode_refused.checked_add(ddec).is_some() {
            prop_assert_eq!(delta.decode_refused, ddec);
        }
        if base.boundary_refused.checked_add(dbnd).is_some() {
            prop_assert_eq!(delta.boundary_refused, dbnd);
        }
        if base.gate_refused.checked_add(dgate).is_some() {
            prop_assert_eq!(delta.gate_refused, dgate);
        }

        // Reversing order saturates cleanly at zero (never underflows).
        let back = base.delta_since(&later);
        prop_assert_eq!(back, RelayIngestMetrics::default());
    }

    #[test]
    fn delta_since_boundary_max_values(m in arb_metrics()) {
        let max = RelayIngestMetrics {
            forwarded: u64::MAX,
            duplicates: u64::MAX,
            decode_refused: u64::MAX,
            boundary_refused: u64::MAX,
            gate_refused: u64::MAX,
        };
        prop_assert_eq!(m.delta_since(&max), RelayIngestMetrics::default());
        prop_assert_eq!(max.total_received(), u64::MAX);
        prop_assert_eq!(max.total_refused(), u64::MAX);
        prop_assert_eq!(max.acceptance_rate_bps(), 10_000);
        prop_assert_eq!(max.refusal_rate_bps(), 10_000);
    }
}
