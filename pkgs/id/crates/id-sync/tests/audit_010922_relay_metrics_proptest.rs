//! Property-based tests for `RelayIngestMetrics` and `ForwardingMetrics` invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::forwarding_sink::{DropLocal, ForwardingMetrics};
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use proptest::prelude::*;

fn arb_ingest_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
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

fn arb_bounded_ingest_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        0_u64..=1_000_000_000,
        0_u64..=1_000_000_000,
        0_u64..=1_000_000_000,
        0_u64..=1_000_000_000,
        0_u64..=1_000_000_000,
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

fn arb_forwarding_metrics() -> impl Strategy<Value = ForwardingMetrics> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
    )
        .prop_map(
            |(
                local_delivered,
                boundary_refused,
                fanout_spawned,
                fanout_delivered,
                fanout_failed,
            )| {
                ForwardingMetrics {
                    local_delivered,
                    boundary_refused,
                    fanout_spawned,
                    fanout_delivered,
                    fanout_failed,
                }
            },
        )
}

proptest! {
    #[test]
    fn ingest_totals_and_rates_never_overflow(m in arb_ingest_metrics()) {
        let refused = m.total_refused();
        let total = m.total_received();

        prop_assert!(refused >= m.decode_refused);
        prop_assert!(refused >= m.boundary_refused);
        prop_assert!(refused >= m.gate_refused);
        prop_assert!(total >= m.forwarded);
        prop_assert!(total >= m.duplicates);
        prop_assert!(total >= refused);

        let all_zero = m.forwarded == 0
            && m.duplicates == 0
            && m.decode_refused == 0
            && m.boundary_refused == 0
            && m.gate_refused == 0;
        prop_assert_eq!(m.is_empty(), all_zero);

        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();
        prop_assert!(acc <= 10_000);
        prop_assert!(rej <= 10_000);
        if all_zero {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 0);
        }
    }

    #[test]
    fn ingest_rates_sum_within_bps_budget_when_non_saturating(m in arb_bounded_ingest_metrics()) {
        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();
        prop_assert!(acc + rej <= 10_000);

        if m.duplicates == 0 && !m.is_empty() {
            prop_assert!(acc + rej >= 9_999);
            prop_assert!(acc + rej <= 10_000);
        }
        if m.forwarded == 0 {
            prop_assert_eq!(acc, 0);
        }
        if m.total_refused() == 0 {
            prop_assert_eq!(rej, 0);
        }
        if m.forwarded > 0 && m.duplicates == 0 && m.total_refused() == 0 {
            prop_assert_eq!(acc, 10_000);
            prop_assert_eq!(rej, 0);
        }
        if m.total_refused() > 0 && m.forwarded == 0 && m.duplicates == 0 {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 10_000);
        }
    }

    #[test]
    fn ingest_delta_since_identities_and_saturation(
        earlier in arb_ingest_metrics(),
        later in arb_ingest_metrics(),
    ) {
        prop_assert!(earlier.delta_since(&earlier).is_empty());
        prop_assert_eq!(earlier.delta_since(&RelayIngestMetrics::default()), earlier);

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
    fn forwarding_metrics_empty_and_delta_invariants(
        earlier in arb_forwarding_metrics(),
        later in arb_forwarding_metrics(),
    ) {
        let all_zero = earlier.local_delivered == 0
            && earlier.boundary_refused == 0
            && earlier.fanout_spawned == 0
            && earlier.fanout_delivered == 0
            && earlier.fanout_failed == 0;
        prop_assert_eq!(earlier.is_empty(), all_zero);

        prop_assert!(earlier.delta_since(&earlier).is_empty());
        prop_assert_eq!(earlier.delta_since(&ForwardingMetrics::default()), earlier);

        let delta = later.delta_since(&earlier);
        prop_assert_eq!(
            delta.local_delivered,
            later.local_delivered.saturating_sub(earlier.local_delivered)
        );
        prop_assert_eq!(
            delta.boundary_refused,
            later.boundary_refused.saturating_sub(earlier.boundary_refused)
        );
        prop_assert_eq!(
            delta.fanout_spawned,
            later.fanout_spawned.saturating_sub(earlier.fanout_spawned)
        );
        prop_assert_eq!(
            delta.fanout_delivered,
            later.fanout_delivered.saturating_sub(earlier.fanout_delivered)
        );
        prop_assert_eq!(
            delta.fanout_failed,
            later.fanout_failed.saturating_sub(earlier.fanout_failed)
        );
    }
}

#[test]
fn metrics_boundary_u64_max_saturates_cleanly() {
    let max_ingest = RelayIngestMetrics {
        forwarded: u64::MAX,
        duplicates: u64::MAX,
        decode_refused: u64::MAX,
        boundary_refused: u64::MAX,
        gate_refused: u64::MAX,
    };
    assert!(!max_ingest.is_empty());
    assert_eq!(max_ingest.total_refused(), u64::MAX);
    assert_eq!(max_ingest.total_received(), u64::MAX);
    assert_eq!(max_ingest.acceptance_rate_bps(), 10_000);
    assert_eq!(max_ingest.refusal_rate_bps(), 10_000);
    assert!(max_ingest.delta_since(&max_ingest).is_empty());

    let max_fwd = ForwardingMetrics {
        local_delivered: u64::MAX,
        boundary_refused: u64::MAX,
        fanout_spawned: u64::MAX,
        fanout_delivered: u64::MAX,
        fanout_failed: u64::MAX,
    };
    assert!(!max_fwd.is_empty());
    assert!(max_fwd.delta_since(&max_fwd).is_empty());
    assert!(
        ForwardingMetrics::default()
            .delta_since(&max_fwd)
            .is_empty()
    );
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
    let drop_local = DropLocal;
    let copied = drop_local;
    assert_eq!(format!("{copied:?}"), "DropLocal");
}
