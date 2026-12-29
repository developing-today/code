//! Property-based tests for `id_sync::forwarding_sink` metrics arithmetic,
//! saturating deltas, `DropLocal`, and `NextPeers` contracts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::forwarding_sink::{DropLocal, ForwardingMetrics, LocalSink, NextPeers};
use proptest::prelude::*;

fn arb_metrics() -> impl Strategy<Value = ForwardingMetrics> {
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn forwarding_metrics_is_empty_and_self_delta_invariants_hold(m in arb_metrics()) {
        let zero = ForwardingMetrics::default();
        prop_assert!(zero.is_empty());

        let expected_empty = m.local_delivered == 0
            && m.boundary_refused == 0
            && m.fanout_spawned == 0
            && m.fanout_delivered == 0
            && m.fanout_failed == 0;
        prop_assert_eq!(m.is_empty(), expected_empty);

        // Delta from default is identity; delta from self is empty.
        prop_assert_eq!(m.delta_since(&zero), m);
        prop_assert_eq!(m.delta_since(&m), zero);
        prop_assert!(m.delta_since(&m).is_empty());
    }

    #[test]
    fn forwarding_metrics_delta_since_saturates_without_underflow(
        a in arb_metrics(),
        b in arb_metrics(),
    ) {
        let delta = a.delta_since(&b);
        prop_assert_eq!(delta.local_delivered, a.local_delivered.saturating_sub(b.local_delivered));
        prop_assert_eq!(delta.boundary_refused, a.boundary_refused.saturating_sub(b.boundary_refused));
        prop_assert_eq!(delta.fanout_spawned, a.fanout_spawned.saturating_sub(b.fanout_spawned));
        prop_assert_eq!(delta.fanout_delivered, a.fanout_delivered.saturating_sub(b.fanout_delivered));
        prop_assert_eq!(delta.fanout_failed, a.fanout_failed.saturating_sub(b.fanout_failed));
    }

    #[test]
    fn forwarding_metrics_monotone_deltas_compose_additively(
        base in (0_u64..1_000_000, 0_u64..1_000_000, 0_u64..1_000_000, 0_u64..1_000_000, 0_u64..1_000_000),
        d1 in (0_u64..1_000_000, 0_u64..1_000_000, 0_u64..1_000_000, 0_u64..1_000_000, 0_u64..1_000_000),
        d2 in (0_u64..1_000_000, 0_u64..1_000_000, 0_u64..1_000_000, 0_u64..1_000_000, 0_u64..1_000_000),
    ) {
        let m0 = ForwardingMetrics {
            local_delivered: base.0,
            boundary_refused: base.1,
            fanout_spawned: base.2,
            fanout_delivered: base.3,
            fanout_failed: base.4,
        };
        let m1 = ForwardingMetrics {
            local_delivered: m0.local_delivered + d1.0,
            boundary_refused: m0.boundary_refused + d1.1,
            fanout_spawned: m0.fanout_spawned + d1.2,
            fanout_delivered: m0.fanout_delivered + d1.3,
            fanout_failed: m0.fanout_failed + d1.4,
        };
        let m2 = ForwardingMetrics {
            local_delivered: m1.local_delivered + d2.0,
            boundary_refused: m1.boundary_refused + d2.1,
            fanout_spawned: m1.fanout_spawned + d2.2,
            fanout_delivered: m1.fanout_delivered + d2.3,
            fanout_failed: m1.fanout_failed + d2.4,
        };

        let s01 = m1.delta_since(&m0);
        let s12 = m2.delta_since(&m1);
        let s02 = m2.delta_since(&m0);

        prop_assert_eq!(s01.local_delivered + s12.local_delivered, s02.local_delivered);
        prop_assert_eq!(s01.boundary_refused + s12.boundary_refused, s02.boundary_refused);
        prop_assert_eq!(s01.fanout_spawned + s12.fanout_spawned, s02.fanout_spawned);
        prop_assert_eq!(s01.fanout_delivered + s12.fanout_delivered, s02.fanout_delivered);
        prop_assert_eq!(s01.fanout_failed + s12.fanout_failed, s02.fanout_failed);
    }

    #[test]
    fn drop_local_accepts_any_relayed_message_and_empty_next_peers_is_empty(
        key_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,16}",
        seq in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let env = ChainedEnvelope::signed(
            &key,
            &group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            1_000,
        )
        .unwrap();
        let msg = RelayedMessage {
            envelope: env,
            hops: Vec::new(),
        };
        DropLocal.deliver(&msg);

        let empty_peers: Vec<(String, iroh::EndpointAddr)> = Vec::new();
        prop_assert!(empty_peers.next_peers().is_empty());
    }
}
