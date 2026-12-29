#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for `id_sync::relay_gate`,
//! `id_sync::relay_ingest`, and `id_sync::forwarding_sink` (run 20261223-222003).
//!
//! Covers:
//! - `RelayGate` allowlist authorization, duplicate suppression, hop-cap enforcement,
//!   and `DropLocal` local-sink hand-off.
//! - `RelayIngestMetrics` saturating `total_refused` / `total_received` arithmetic
//!   and `CHAINED_RELAY_ALPN` protocol identifier stability.
//! - Multi-hop `RelayGate` forwarding (`relay_a` -> `relay_b`) preserving
//!   `message_id`, incrementing hop count, recording via `LocalSink`, and refusing
//!   loop-back to an already-visited relay.

use std::sync::Mutex;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::forwarding_sink::{DropLocal, LocalSink};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use proptest::prelude::*;

struct RecordingLocalSink {
    seen_ids: Mutex<Vec<String>>,
}

impl RecordingLocalSink {
    const fn new() -> Self {
        Self {
            seen_ids: Mutex::new(Vec::new()),
        }
    }

    fn count(&self) -> usize {
        self.seen_ids.lock().unwrap().len()
    }
}

impl LocalSink for RecordingLocalSink {
    fn deliver(&self, forwarded: &RelayedMessage) {
        if let Ok(id) = forwarded.envelope.message_id() {
            self.seen_ids.lock().unwrap().push(id);
        }
    }
}

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn relay_gate_allowlist_forward_dedupe_hop_cap_and_drop_local_sink(
        origin_seed in key_strategy(),
        relay_seed in key_strategy(),
        group in "[a-z][a-z0-9-]{2,14}",
        seq in 1_u64..10_000,
        bytes in prop::collection::vec(any::<u8>(), 1..=48),
        at in 10_u64..500_000,
    ) {
        prop_assume!(origin_seed != relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes },
            at,
        )
        .unwrap();
        let orig_id = env.message_id().unwrap();
        let msg = RelayedMessage::new(env.clone());

        // Empty allowlist refuses origin.
        let mut closed = RelayGate::new(&relay_key, AllowlistFrontier::new());
        prop_assert_eq!(
            closed.decide(&msg, at + 1),
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: env.origin.clone(),
                group: group.clone(),
            })
        );
        prop_assert_eq!(closed.forwarded(), 0);

        // Authorized origin forwards once, delivers to DropLocal, and dedupes on replay.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &env.origin);
        let mut gate = RelayGate::new(&relay_key, frontier.clone());
        let drop_sink = DropLocal;
        match gate.decide(&msg, at + 1) {
            GateDecision::Forward(fwd) => {
                prop_assert_eq!(fwd.hops.len(), 1);
                prop_assert_eq!(fwd.envelope.message_id().unwrap(), orig_id);
                drop_sink.deliver(&fwd);
            }
            GateDecision::Refuse(r) => prop_assert!(false, "unexpected refusal: {r}"),
        }
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);
        prop_assert_eq!(
            gate.decide(&msg, at + 2),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );

        // Zero hop cap refuses with CapReached.
        let mut capped = RelayGate::with_max_hops(&relay_key, frontier, 0);
        prop_assert_eq!(
            capped.decide(&msg, at + 1),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
    }

    #[test]
    fn relay_ingest_metrics_saturating_totals_and_alpn_invariant(
        forwarded in any::<u64>(),
        duplicates in any::<u64>(),
        decode_refused in any::<u64>(),
        boundary_refused in any::<u64>(),
        gate_refused in any::<u64>(),
    ) {
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
        let metrics = RelayIngestMetrics {
            forwarded,
            duplicates,
            decode_refused,
            boundary_refused,
            gate_refused,
        };
        let expected_refused = decode_refused
            .saturating_add(boundary_refused)
            .saturating_add(gate_refused);
        let expected_received = forwarded
            .saturating_add(duplicates)
            .saturating_add(expected_refused);
        prop_assert_eq!(metrics.total_refused(), expected_refused);
        prop_assert_eq!(metrics.total_received(), expected_received);
        prop_assert!(metrics.total_received() >= metrics.total_refused());
    }

    #[test]
    fn relay_gate_multi_hop_chain_and_local_sink_recording(
        origin_seed in key_strategy(),
        relay_a_seed in key_strategy(),
        relay_b_seed in key_strategy(),
        group in "[a-z][a-z0-9-]{2,12}",
        seq in 1_u64..1_000,
        at in 100_u64..100_000,
    ) {
        prop_assume!(origin_seed != relay_a_seed);
        prop_assume!(origin_seed != relay_b_seed);
        prop_assume!(relay_a_seed != relay_b_seed);

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_a_key = SigningKey::from_bytes(&relay_a_seed);
        let relay_b_key = SigningKey::from_bytes(&relay_b_seed);

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline {
                bytes: b"multi-hop".to_vec(),
            },
            at,
        )
        .unwrap();
        let orig_id = env.message_id().unwrap();

        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &env.origin);
        let mut gate_a = RelayGate::new(&relay_a_key, frontier.clone());
        let mut gate_b = RelayGate::new(&relay_b_key, frontier);
        let sink = RecordingLocalSink::new();

        let hop1 = match gate_a.decide(&RelayedMessage::new(env), at + 1) {
            GateDecision::Forward(fwd) => {
                sink.deliver(&fwd);
                fwd
            }
            GateDecision::Refuse(r) => {
                prop_assert!(false, "hop1 unexpectedly refused: {r}");
                unreachable!();
            }
        };
        prop_assert_eq!(hop1.hops.len(), 1);
        prop_assert_eq!(hop1.envelope.message_id().unwrap(), orig_id.clone());

        let hop2 = match gate_b.decide(&hop1, at + 2) {
            GateDecision::Forward(fwd) => {
                sink.deliver(&fwd);
                fwd
            }
            GateDecision::Refuse(r) => {
                prop_assert!(false, "hop2 unexpectedly refused: {r}");
                unreachable!();
            }
        };
        prop_assert_eq!(hop2.hops.len(), 2);
        prop_assert_eq!(hop2.envelope.message_id().unwrap(), orig_id);
        prop_assert_eq!(sink.count(), 2);

        // Sending hop2 back to gate_a must be refused (duplicate / loop).
        prop_assert!(matches!(
            gate_a.decide(&hop2, at + 3),
            GateDecision::Refuse(_)
        ));
    }
}
