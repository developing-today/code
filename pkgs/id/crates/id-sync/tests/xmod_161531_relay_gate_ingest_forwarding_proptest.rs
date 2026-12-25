//! Cross-module property-based tests for `relay_gate`, `relay_ingest`, and `forwarding_sink`.
//!
//! Run 36 (`20261223-161531`) — producer-complete, statically audited.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::forwarding_sink::{DropLocal, LocalSink, NextPeers};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use iroh::EndpointAddr;
use iroh_base::EndpointId;
use proptest::prelude::*;

fn signed_relayed(
    origin_key: &SigningKey,
    group: &str,
    seq: u64,
    class: &str,
    bytes: Vec<u8>,
    at: u64,
) -> RelayedMessage {
    let env = ChainedEnvelope::signed(
        origin_key,
        group,
        seq,
        Vec::new(),
        class,
        ChainedContent::Inline { bytes },
        at,
    )
    .expect("valid signed chained envelope");
    RelayedMessage::new(env)
}

proptest! {
    #[test]
    fn relay_gate_forwards_authorized_and_dedupes_replay(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,20}",
        class in "[a-z0-9._-]{1,16}",
        seq in 0u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 0..64),
        at in 1_000u64..1_000_000,
        received_at in 1_000u64..1_000_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_hex = hex_encode(&origin_key.verifying_key().to_bytes());

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_hex);
        let mut gate = RelayGate::new(&relay_key, frontier);

        let msg = signed_relayed(&origin_key, &group, seq, &class, payload, at);
        let orig_id = msg.message_id().expect("message id");

        let forwarded = match gate.decide(&msg, received_at) {
            GateDecision::Forward(f) => f,
            GateDecision::Refuse(r) => {
                prop_assert!(false, "expected Forward, got Refuse({r:?})");
                unreachable!();
            }
        };

        prop_assert_eq!(forwarded.message_id().expect("forwarded id"), orig_id);
        prop_assert_eq!(forwarded.envelope.clone(), msg.envelope.clone());
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(forwarded.hops[0].relay.as_str(), gate.relay_id());
        prop_assert!(forwarded.check_hops().is_ok());
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Local delivery sink accepts forwarded messages as a safe no-op.
        DropLocal.deliver(&forwarded);

        // Replaying the same message is suppressed as Duplicate.
        prop_assert_eq!(
            gate.decide(&msg, received_at.saturating_add(1)),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn relay_gate_refuses_unauthorized_without_mutating_dedupe(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,20}",
        other_group in "[a-z0-9_-]{1,20}",
        payload in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assume!(group != other_group);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_hex = hex_encode(&origin_key.verifying_key().to_bytes());

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&other_group, &origin_hex);
        let mut gate = RelayGate::new(&relay_key, frontier);

        let msg = signed_relayed(&origin_key, &group, 1, "durable", payload, 10_000);
        prop_assert_eq!(
            gate.decide(&msg, 10_001),
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: origin_hex,
                group,
            })
        );
        prop_assert_eq!(gate.forwarded(), 0);
        prop_assert_eq!(gate.dedupe_len(), 0);
    }

    #[test]
    fn relay_gate_enforces_hop_cap_and_loop_detection(
        origin_seed in any::<[u8; 32]>(),
        relay_a_seed in any::<[u8; 32]>(),
        relay_b_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,16}",
        payload in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assume!(relay_a_seed != relay_b_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_a = SigningKey::from_bytes(&relay_a_seed);
        let relay_b = SigningKey::from_bytes(&relay_b_seed);
        let origin_hex = hex_encode(&origin_key.verifying_key().to_bytes());

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_hex);

        let mut gate_a = RelayGate::with_max_hops(&relay_a, frontier.clone(), 1);
        let mut gate_b = RelayGate::with_max_hops(&relay_b, frontier.clone(), 1);
        let mut fresh_gate_a = RelayGate::with_max_hops(&relay_a, frontier, 4);

        let msg = signed_relayed(&origin_key, &group, 0, "durable", payload, 5_000);
        let hop1 = match gate_a.decide(&msg, 5_001) {
            GateDecision::Forward(m) => m,
            GateDecision::Refuse(r) => {
                prop_assert!(false, "expected hop 1 forward, got {r:?}");
                unreachable!();
            }
        };

        // Gate B has max_hops = 1 and hop1 already has 1 hop -> CapReached.
        prop_assert_eq!(
            gate_b.decide(&hop1, 5_002),
            GateDecision::Refuse(GateRefusal::CapReached)
        );

        // A fresh gate with relay A's key sees relay A already in the hop chain -> AlreadyInChain.
        prop_assert_eq!(
            fresh_gate_a.decide(&hop1, 5_003),
            GateDecision::Refuse(GateRefusal::AlreadyInChain)
        );
    }

    #[test]
    fn relay_gate_bounded_dedupe_tracks_evictions(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        cap in 1usize..7,
        count in 1usize..14,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_hex = hex_encode(&origin_key.verifying_key().to_bytes());

        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp", &origin_hex);
        let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier, cap);

        for i in 0..count {
            let msg = signed_relayed(&origin_key, "grp", i as u64, "durable", vec![i as u8], 1000 + i as u64);
            let decision = gate.decide(&msg, 2000 + i as u64);
            prop_assert!(matches!(decision, GateDecision::Forward(_)));
            prop_assert!(gate.dedupe_len() <= gate.dedupe_capacity());
        }
        prop_assert_eq!(gate.dedupe_capacity(), cap);
        prop_assert_eq!(gate.dedupe_len(), count.min(cap));
        prop_assert_eq!(gate.evicted_count(), count.saturating_sub(cap) as u64);
    }

    #[test]
    fn relay_ingest_metrics_and_next_peers_invariants(
        forwarded in 0u64..100_000,
        duplicates in 0u64..100_000,
        decode_refused in 0u64..100_000,
        boundary_refused in 0u64..100_000,
        gate_refused in 0u64..100_000,
        peer_seeds in prop::collection::vec(any::<[u8; 32]>(), 0..6),
    ) {
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
        let metrics = RelayIngestMetrics {
            forwarded,
            duplicates,
            decode_refused,
            boundary_refused,
            gate_refused,
        };
        let expected_refused = decode_refused + boundary_refused + gate_refused;
        prop_assert_eq!(metrics.total_refused(), expected_refused);
        prop_assert_eq!(metrics.total_received(), forwarded + duplicates + expected_refused);

        let peers: Vec<(String, EndpointAddr)> = peer_seeds
            .iter()
            .map(|seed| {
                let key = SigningKey::from_bytes(seed);
                let id_bytes = key.verifying_key().to_bytes();
                let ep = EndpointId::from_bytes(&id_bytes).expect("valid endpoint id");
                (hex_encode(&id_bytes), EndpointAddr::from(ep))
            })
            .collect();
        prop_assert_eq!(peers.next_peers(), peers);
    }
}
