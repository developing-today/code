//! Cross-module property-based tests for `relay_gate`, `relay_ingest`, and
//! `forwarding_sink` (run 20261223-181335).
//!
//! Verifies `relay_gate` validate-before-forward semantics (origin byte &
//! message-ID preservation, forged-envelope rejection, membership frontier
//! authorization, duplicate refusal, loop detection, hop-cap enforcement, and
//! bounded dedupe eviction); `relay_ingest` ALPN, `RelayIngestMetrics` totals,
//! and `ChainedRelayProtocol` construction; and `forwarding_sink` `DropLocal`
//! and `NextPeers` contracts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::forwarding_sink::{DropLocal, LocalSink, NextPeers};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use id_sync::relay_ingest::{
    CHAINED_RELAY_ALPN, ChainedRelayProtocol, ChainedSink, RelayIngestMetrics,
};
use proptest::prelude::*;

fn hex_encode_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[derive(Debug, Default)]
struct NoopChainedSink;

impl ChainedSink for NoopChainedSink {
    fn deliver(&self, _msg: &RelayedMessage) {}
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_relay_gate_forward_forged_unauth_dup_loop_cap_and_dedupe(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        group in "[a-z][a-z0-9-]{2,12}",
        seq in 0_u64..1_000,
    ) {
        prop_assume!(relay1_seed != relay2_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let origin_id = hex_encode_lower(&origin_key.verifying_key().to_bytes());
        let relay1_key = SigningKey::from_bytes(&relay1_seed);
        let relay2_key = SigningKey::from_bytes(&relay2_seed);

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            1_000,
        )
        .unwrap();
        let inbound = RelayedMessage::new(env.clone());
        let orig_msg_id = inbound.message_id().unwrap();

        // 1. Unauthorized origin is refused before forwarding.
        let mut unauth_gate = RelayGate::new(&relay1_key, AllowlistFrontier::new());
        prop_assert!(matches!(
            unauth_gate.decide(&inbound, 2_000),
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        ), "expected NotAuthorized");
        prop_assert_eq!(unauth_gate.forwarded(), 0);

        // 2. Authorized origin forwards with hop appended and unchanged envelope/message_id.
        let mut frontier1 = AllowlistFrontier::new();
        frontier1.allow(&group, &origin_id);
        let mut gate1 = RelayGate::with_max_hops(&relay1_key, frontier1, 2);
        let forwarded1 = match gate1.decide(&inbound, 2_000) {
            GateDecision::Forward(msg) => msg,
            other => {
                prop_assert!(false, "expected Forward, got {other:?}");
                unreachable!();
            }
        };
        prop_assert_eq!(forwarded1.message_id().unwrap(), orig_msg_id);
        prop_assert_eq!(forwarded1.envelope.clone(), inbound.envelope.clone());
        prop_assert_eq!(forwarded1.hops.len(), 1);
        let relay_id1 = gate1.relay_id();
        prop_assert_eq!(forwarded1.hops[0].relay.as_str(), relay_id1.as_str());
        prop_assert_eq!(gate1.forwarded(), 1);

        // 3. Replaying same message to gate1 is refused as Duplicate.
        prop_assert_eq!(
            gate1.decide(&inbound, 2_001),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );

        // 4. Forged envelope is refused with InvalidEnvelope.
        let mut forged = env;
        forged.content = ChainedContent::Inline { bytes: b"tampered".to_vec() };
        prop_assert!(matches!(
            gate1.decide(&RelayedMessage::new(forged), 2_002),
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));

        // 5. Hop-cap enforcement on relay2 with max_hops = 1 refuses a 1-hop message.
        let mut frontier2 = AllowlistFrontier::new();
        frontier2.allow(&group, &origin_id);
        let mut capped_gate = RelayGate::with_max_hops(&relay2_key, frontier2, 1);
        prop_assert_eq!(
            capped_gate.decide(&forwarded1, 2_003),
            GateDecision::Refuse(GateRefusal::CapReached)
        );

        // 6. Loop detection: fresh gate with relay1's key refuses message already carrying relay1's hop.
        let mut frontier_loop = AllowlistFrontier::new();
        frontier_loop.allow(&group, &origin_id);
        let mut loop_gate = RelayGate::with_max_hops(&relay1_key, frontier_loop, 4);
        prop_assert_eq!(
            loop_gate.decide(&forwarded1, 2_004),
            GateDecision::Refuse(GateRefusal::AlreadyInChain)
        );

        // 7. Bounded dedupe eviction tracks evicted_count accurately.
        let mut frontier_dedupe = AllowlistFrontier::new();
        frontier_dedupe.allow(&group, &origin_id);
        let mut bounded_gate = RelayGate::new(&relay2_key, frontier_dedupe).with_dedupe_limit(2);
        prop_assert_eq!(bounded_gate.dedupe_capacity(), 2);
        for i in 0_u64..4 {
            let e = ChainedEnvelope::signed(
                &origin_key,
                &group,
                seq + 10 + i,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![i as u8] },
                3_000 + i,
            )
            .unwrap();
            prop_assert!(matches!(
                bounded_gate.decide(&RelayedMessage::new(e), 4_000 + i),
                GateDecision::Forward(_)
            ));
        }
        prop_assert_eq!(bounded_gate.dedupe_len(), 2);
        prop_assert_eq!(bounded_gate.evicted_count(), 2);
    }

    #[test]
    fn prop_relay_ingest_metrics_protocol_and_forwarding_sink_contracts(
        forwarded in 0_u64..10_000,
        duplicates in 0_u64..10_000,
        decode_refused in 0_u64..10_000,
        boundary_refused in 0_u64..10_000,
        gate_refused in 0_u64..10_000,
        relay_seed in any::<[u8; 32]>(),
        origin_seed in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

        let m = RelayIngestMetrics {
            forwarded,
            duplicates,
            decode_refused,
            boundary_refused,
            gate_refused,
        };
        prop_assert_eq!(m.total_refused(), decode_refused + boundary_refused + gate_refused);
        prop_assert_eq!(m.total_received(), forwarded + duplicates + m.total_refused());

        let relay_key = SigningKey::from_bytes(&relay_seed);
        let proto = ChainedRelayProtocol::new(
            RelayGate::new(&relay_key, AllowlistFrontier::new()),
            NoopChainedSink,
        );
        prop_assert!(!proto.has_boundary_gate());
        prop_assert_eq!(proto.metrics(), RelayIngestMetrics::default());

        // DropLocal accepts any RelayedMessage without panicking, and empty NextPeers returns empty vec.
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let env = ChainedEnvelope::signed(
            &origin_key,
            "grp",
            0,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: b"ok".to_vec() },
            1_000,
        )
        .unwrap();
        DropLocal.deliver(&RelayedMessage::new(env));

        let peers: Vec<(String, iroh::EndpointAddr)> = Vec::new();
        prop_assert!(peers.next_peers().is_empty());
    }
}
