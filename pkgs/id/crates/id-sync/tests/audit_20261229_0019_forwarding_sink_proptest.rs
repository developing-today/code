//! Property-based integration tests for `id_sync::forwarding_sink` (Crate Audit 1A).
//!
//! Covers `ForwardingMetrics` saturating `delta_since` and `is_empty` algebraic
//! invariants, `NextPeers` preservation for `Vec<(String, EndpointAddr)>`,
//! `DropLocal` no-op behavior, and `ForwardingSink` builder flags, `Debug`
//! formatting, and local/boundary-refused delivery counters.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, HopRecord, RelayedMessage};
use id_sync::forwarding_sink::{
    DropLocal, ForwardingMetrics, ForwardingSink, LocalSink, NextPeers,
};
use id_sync::relay_gate::AllowlistFrontier;
use id_sync::relay_ingest::{ChainedSink, RelayBoundaryGate};
use iroh::endpoint::{RelayMode, presets};
use iroh::{Endpoint, EndpointAddr};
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
            )| ForwardingMetrics {
                local_delivered,
                boundary_refused,
                fanout_spawned,
                fanout_delivered,
                fanout_failed,
            },
        )
}

struct DenyRelayBoundary;

impl RelayBoundaryGate for DenyRelayBoundary {
    fn check_relay(&self, _origin: &str) -> id_core::boundary_surfaces::FrameworkOutcome {
        id_core::boundary_surfaces::FrameworkOutcome::Deny {
            placement: Vec::new(),
            assurance: Vec::new(),
        }
    }
}

async fn minimal_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap()
}

fn sample_message(seed: u8, seq: u64) -> RelayedMessage {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let envelope = ChainedEnvelope::signed(
        &key,
        "group-audit",
        seq,
        Vec::new(),
        "durable",
        ChainedContent::Inline {
            bytes: b"audit-payload".to_vec(),
        },
        1_000 + seq,
    )
    .unwrap();
    RelayedMessage {
        envelope,
        hops: vec![HopRecord {
            relay: "relay-self".to_owned(),
            previous_hop: None,
            received_at: 1_000 + seq,
            signature: "0".repeat(128),
        }],
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `is_empty()` holds if and only if all five counters are zero.
    #[test]
    fn metrics_is_empty_iff_all_zero(m in metrics_strategy()) {
        let all_zero = m.local_delivered == 0
            && m.boundary_refused == 0
            && m.fanout_spawned == 0
            && m.fanout_delivered == 0
            && m.fanout_failed == 0;
        prop_assert_eq!(m.is_empty(), all_zero);
        prop_assert!(ForwardingMetrics::default().is_empty());
    }

    /// `delta_since` computes exact saturating per-counter differences,
    /// satisfies self-cancellation and zero-identity, and never exceeds `self`.
    #[test]
    fn metrics_delta_since_algebraic_and_saturating_invariants(
        later in metrics_strategy(),
        earlier in metrics_strategy(),
    ) {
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

        // Bounded by `later`.
        prop_assert!(delta.local_delivered <= later.local_delivered);
        prop_assert!(delta.boundary_refused <= later.boundary_refused);
        prop_assert!(delta.fanout_spawned <= later.fanout_spawned);
        prop_assert!(delta.fanout_delivered <= later.fanout_delivered);
        prop_assert!(delta.fanout_failed <= later.fanout_failed);

        // Identity and self-cancellation.
        prop_assert!(later.delta_since(&later).is_empty());
        prop_assert_eq!(later.delta_since(&ForwardingMetrics::default()), later);
        prop_assert!(ForwardingMetrics::default().delta_since(&later).is_empty());
    }

    /// For monotone snapshots (`earlier <= later` componentwise), adding the
    /// delta back to `earlier` reconstructs `later` exactly without overflow.
    #[test]
    fn metrics_delta_reconstructs_monotone_snapshots(
        base in (0u64..=1_000_000, 0u64..=1_000_000, 0u64..=1_000_000, 0u64..=1_000_000, 0u64..=1_000_000),
        inc in (0u64..=1_000_000, 0u64..=1_000_000, 0u64..=1_000_000, 0u64..=1_000_000, 0u64..=1_000_000),
    ) {
        let earlier = ForwardingMetrics {
            local_delivered: base.0,
            boundary_refused: base.1,
            fanout_spawned: base.2,
            fanout_delivered: base.3,
            fanout_failed: base.4,
        };
        let later = ForwardingMetrics {
            local_delivered: base.0 + inc.0,
            boundary_refused: base.1 + inc.1,
            fanout_spawned: base.2 + inc.2,
            fanout_delivered: base.3 + inc.3,
            fanout_failed: base.4 + inc.4,
        };
        let delta = later.delta_since(&earlier);
        prop_assert_eq!(delta.local_delivered, inc.0);
        prop_assert_eq!(delta.boundary_refused, inc.1);
        prop_assert_eq!(delta.fanout_spawned, inc.2);
        prop_assert_eq!(delta.fanout_delivered, inc.3);
        prop_assert_eq!(delta.fanout_failed, inc.4);
    }
}

#[tokio::test]
async fn forwarding_sink_builders_debug_and_delivery_counters() {
    let ep = minimal_endpoint().await;
    let peer_addr = EndpointAddr::from_parts(ep.id(), std::iter::empty::<iroh::TransportAddr>());

    // NextPeers impl for Vec preserves order and elements verbatim.
    let peers = vec![
        ("peer-a".to_owned(), peer_addr.clone()),
        ("peer-b".to_owned(), peer_addr.clone()),
    ];
    assert_eq!(peers.next_peers(), peers);

    // Base sink defaults and Debug output.
    let empty_sink = ForwardingSink::fanning_out("relay-self", ep.clone(), Vec::new());
    assert_eq!(empty_sink.self_id(), "relay-self");
    assert!(!empty_sink.has_boundary_gate());
    assert!(!empty_sink.has_group_frontier());
    assert!(empty_sink.metrics().is_empty());
    let dbg = format!("{empty_sink:?}");
    assert!(dbg.contains("ForwardingSink"));
    assert!(dbg.contains("relay-self"));

    // DropLocal is a safe no-op; empty peer delivery increments local_delivered only.
    let msg = sample_message(9, 0);
    DropLocal.deliver(&msg);
    empty_sink.deliver(&msg);
    empty_sink.deliver(&msg);
    assert_eq!(
        empty_sink.metrics(),
        ForwardingMetrics {
            local_delivered: 2,
            boundary_refused: 0,
            fanout_spawned: 0,
            fanout_delivered: 0,
            fanout_failed: 0,
        }
    );

    // Builder flags + boundary denial stops fan-out before spawning tasks.
    let guarded =
        ForwardingSink::fanning_out("relay-self", ep, vec![("peer-next".to_owned(), peer_addr)])
            .with_boundary_gate(Arc::new(DenyRelayBoundary))
            .with_group_frontier(Arc::new(AllowlistFrontier::default()));
    assert!(guarded.has_boundary_gate());
    assert!(guarded.has_group_frontier());

    // With empty AllowlistFrontier, peer-next is filtered out before boundary check.
    guarded.deliver(&msg);
    assert_eq!(guarded.metrics().local_delivered, 1);
    assert_eq!(guarded.metrics().boundary_refused, 0);
    assert_eq!(guarded.metrics().fanout_spawned, 0);
}
