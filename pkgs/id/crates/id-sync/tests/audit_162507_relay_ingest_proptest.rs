//! Property-based audit tests for [`id_sync::relay_ingest`] (run 20261229-162507).
//!
//! Covers `RelayIngestMetrics` saturating totals across `u64::MAX` boundaries,
//! `is_empty` equivalence, `acceptance_rate_bps` and `refusal_rate_bps` range
//! and additivity bounds, `delta_since` saturating window arithmetic, and
//! `CHAINED_RELAY_ALPN` protocol identifier stability.
//!
//! Refs #2036, #3796.

use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use proptest::prelude::*;

fn metrics_strategy() -> impl Strategy<Value = RelayIngestMetrics> {
    let counter = prop_oneof![
        Just(0u64),
        Just(1u64),
        Just(u64::MAX),
        0u64..=100_000u64,
        any::<u64>(),
    ];
    (
        counter.clone(),
        counter.clone(),
        counter.clone(),
        counter.clone(),
        counter,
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
    fn relay_ingest_metrics_totals_and_rates_never_overflow(m in metrics_strategy()) {
        let refused = m.total_refused();
        let expected_refused = m
            .decode_refused
            .saturating_add(m.boundary_refused)
            .saturating_add(m.gate_refused);
        prop_assert_eq!(refused, expected_refused);

        let total = m.total_received();
        let expected_total = m
            .forwarded
            .saturating_add(m.duplicates)
            .saturating_add(expected_refused);
        prop_assert_eq!(total, expected_total);
        prop_assert_eq!(m.is_empty(), total == 0);

        let accept_bps = m.acceptance_rate_bps();
        let refuse_bps = m.refusal_rate_bps();
        prop_assert!(accept_bps <= 10_000);
        prop_assert!(refuse_bps <= 10_000);

        if total == 0 {
            prop_assert_eq!(accept_bps, 0);
            prop_assert_eq!(refuse_bps, 0);
        } else if u128::from(m.forwarded) + u128::from(m.duplicates) + u128::from(refused)
            <= u128::from(u64::MAX)
        {
            // When total_received does not saturate, acceptance + refusal <= 10_000 bps.
            prop_assert!(accept_bps + refuse_bps <= 10_000);
        }
    }

    #[test]
    fn relay_ingest_metrics_delta_since_obeys_saturating_identities(
        earlier in metrics_strategy(),
        later in metrics_strategy(),
    ) {
        let self_delta = later.delta_since(&later);
        prop_assert!(self_delta.is_empty());
        prop_assert_eq!(self_delta, RelayIngestMetrics::default());

        let from_zero = later.delta_since(&RelayIngestMetrics::default());
        prop_assert_eq!(from_zero, later);

        let delta = later.delta_since(&earlier);
        prop_assert_eq!(delta.forwarded, later.forwarded.saturating_sub(earlier.forwarded));
        prop_assert_eq!(delta.duplicates, later.duplicates.saturating_sub(earlier.duplicates));
        prop_assert_eq!(
            delta.decode_refused,
            later.decode_refused.saturating_sub(earlier.decode_refused)
        );
        prop_assert_eq!(
            delta.boundary_refused,
            later.boundary_refused.saturating_sub(earlier.boundary_refused)
        );
        prop_assert_eq!(
            delta.gate_refused,
            later.gate_refused.saturating_sub(earlier.gate_refused)
        );
    }

    #[test]
    fn relay_ingest_metrics_pure_forwarded_or_refused_hit_10000_bps(count in 1u64..=10_000_000u64) {
        let all_forwarded = RelayIngestMetrics {
            forwarded: count,
            ..RelayIngestMetrics::default()
        };
        prop_assert_eq!(all_forwarded.acceptance_rate_bps(), 10_000);
        prop_assert_eq!(all_forwarded.refusal_rate_bps(), 0);

        let all_refused = RelayIngestMetrics {
            gate_refused: count,
            ..RelayIngestMetrics::default()
        };
        prop_assert_eq!(all_refused.acceptance_rate_bps(), 0);
        prop_assert_eq!(all_refused.refusal_rate_bps(), 10_000);
    }
}

#[test]
fn chained_relay_alpn_matches_v1_wire_contract() {
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
    let zero = RelayIngestMetrics::default();
    assert!(zero.is_empty());
    assert_eq!(zero.total_received(), 0);
    assert_eq!(zero.total_refused(), 0);
    assert_eq!(zero.acceptance_rate_bps(), 0);
    assert_eq!(zero.refusal_rate_bps(), 0);
}
