//! Property-based tests for `id_sync::forwarding_sink` metrics and peer-list invariants.

use id_sync::forwarding_sink::{ForwardingMetrics, NextPeers};
use iroh::EndpointAddr;
use iroh_base::SecretKey;
use proptest::prelude::*;

fn metrics_strategy() -> impl Strategy<Value = ForwardingMetrics> {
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
    fn forwarding_metrics_is_empty_iff_all_counters_zero(m in metrics_strategy()) {
        let all_zero = m.local_delivered == 0
            && m.boundary_refused == 0
            && m.fanout_spawned == 0
            && m.fanout_delivered == 0
            && m.fanout_failed == 0;
        prop_assert_eq!(m.is_empty(), all_zero);
    }

    #[test]
    fn delta_since_self_is_always_empty_and_zero_is_identity(m in metrics_strategy()) {
        prop_assert!(m.delta_since(&m).is_empty());
        prop_assert_eq!(m.delta_since(&ForwardingMetrics::default()), m);
        prop_assert!(ForwardingMetrics::default().delta_since(&m).is_empty());
    }

    #[test]
    fn delta_since_saturates_per_counter_without_underflow(
        later in metrics_strategy(),
        earlier in metrics_strategy(),
    ) {
        let delta = later.delta_since(&earlier);
        prop_assert_eq!(delta.local_delivered, later.local_delivered.saturating_sub(earlier.local_delivered));
        prop_assert_eq!(delta.boundary_refused, later.boundary_refused.saturating_sub(earlier.boundary_refused));
        prop_assert_eq!(delta.fanout_spawned, later.fanout_spawned.saturating_sub(earlier.fanout_spawned));
        prop_assert_eq!(delta.fanout_delivered, later.fanout_delivered.saturating_sub(earlier.fanout_delivered));
        prop_assert_eq!(delta.fanout_failed, later.fanout_failed.saturating_sub(earlier.fanout_failed));
    }

    #[test]
    fn vec_next_peers_returns_exact_clone(
        entries in prop::collection::vec(("[a-z0-9]{1,12}", any::<[u8; 32]>()), 0..8),
    ) {
        let peers: Vec<(String, EndpointAddr)> = entries
            .into_iter()
            .map(|(id, key_bytes)| {
                let addr = EndpointAddr::from(SecretKey::from_bytes(&key_bytes).public());
                (id, addr)
            })
            .collect();
        let snapshot = peers.next_peers();
        prop_assert_eq!(snapshot.len(), peers.len());
        for ((id_a, addr_a), (id_b, addr_b)) in snapshot.iter().zip(peers.iter()) {
            prop_assert_eq!(id_a, id_b);
            prop_assert_eq!(addr_a.id, addr_b.id);
        }
    }
}
