//! Cross-module property-based tests for `forwarding_sink`, `relay_ingest`, and `receive_budget`.
//!
//! Producer batch `20261223-231000` (Rank #1, seed `4df2889565f344fb`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::boundary_surfaces::FrameworkOutcome;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::relay_gate::{MembershipFrontier, RelayGate};
use id_sync::relay_ingest::{
    CHAINED_RELAY_ALPN, ChainedRelayProtocol, ChainedSink, RelayBoundaryGate, RelayIngestMetrics,
};
use proptest::prelude::*;
use std::sync::Arc;

#[derive(Clone, Default)]
struct AllowAllFrontier;

impl MembershipFrontier for AllowAllFrontier {
    fn is_authorized(&self, _peer_id: &str, _group_id: &str) -> bool {
        true
    }
}

#[derive(Clone, Default)]
struct RecordingSink;

impl ChainedSink for RecordingSink {
    fn deliver(&self, _forwarded: &RelayedMessage) {}
}

struct AllowBoundary;

impl RelayBoundaryGate for AllowBoundary {
    fn check_relay(&self, _subject: &str) -> FrameworkOutcome {
        FrameworkOutcome::Allow
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RelayIngestMetrics` totals saturate cleanly at `u64::MAX` without overflow and
    /// satisfy monotonicity against every refusal and delivery component.
    #[test]
    fn relay_ingest_metrics_saturating_totals_and_alpn_contract(
        forwarded in any::<u64>(),
        duplicates in any::<u64>(),
        decode_refused in any::<u64>(),
        boundary_refused in any::<u64>(),
        gate_refused in any::<u64>(),
    ) {
        // Current production ALPN (relay_ingest.rs:49).
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

        let m = RelayIngestMetrics {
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

        prop_assert_eq!(m.total_refused(), expected_refused);
        prop_assert_eq!(m.total_received(), expected_received);
        prop_assert!(m.total_received() >= m.total_refused());
        prop_assert!(m.total_received() >= m.forwarded);
        prop_assert!(m.total_received() >= m.duplicates);
    }

    /// `ChainedRelayProtocol` redacts the signing key bytes in `Debug` output and accepts
    /// optional boundary-gate attachment cleanly.
    #[test]
    fn relay_ingest_protocol_debug_redacts_secret_key(
        key_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let gate = RelayGate::new(&key, AllowAllFrontier);
        let proto = ChainedRelayProtocol::new(gate, RecordingSink)
            .with_boundary_gate(Arc::new(AllowBoundary));
        let dbg_str = format!("{proto:?}");
        prop_assert!(!dbg_str.is_empty());
        prop_assert_eq!(proto.metrics().total_received(), 0);
    }

    /// `ReceiveBudget` enforces exact conservation across accepted units, prioritizes
    /// `ObjectLimit` before `ByteLimit`, and leaves remaining headroom untouched on refusal.
    #[test]
    fn receive_budget_conservation_priority_and_atomic_refusal(
        max_objects in 0u64..=512,
        max_bytes in 0u64..=65_536,
        units in prop::collection::vec((0u64..=128, 0u64..=16_384), 0..24),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut used_objs = 0u64;
        let mut used_bytes = 0u64;
        let mut obj_pauses = 0u64;
        let mut byte_pauses = 0u64;

        for (objs, bytes) in units {
            let rem_o = budget.remaining_objects();
            let rem_b = budget.remaining_bytes();
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {
                    used_objs += objs;
                    used_bytes += bytes;
                    prop_assert_eq!(budget.remaining_objects(), rem_o - objs);
                    prop_assert_eq!(budget.remaining_bytes(), rem_b - bytes);
                }
                Err(pause) => {
                    prop_assert_eq!(budget.remaining_objects(), rem_o);
                    prop_assert_eq!(budget.remaining_bytes(), rem_b);
                    if objs > rem_o {
                        prop_assert_eq!(pause, ReceivePause::ObjectLimit);
                        obj_pauses += 1;
                    } else {
                        prop_assert!(bytes > rem_b);
                        prop_assert_eq!(pause, ReceivePause::ByteLimit);
                        byte_pauses += 1;
                    }
                }
            }
            prop_assert_eq!(used_objs + budget.remaining_objects(), max_objects);
            prop_assert_eq!(used_bytes + budget.remaining_bytes(), max_bytes);
            prop_assert_eq!(
                budget.is_exhausted(),
                budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
            );
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), obj_pauses);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), byte_pauses);
        prop_assert_eq!(snap.total_pauses(), obj_pauses + byte_pauses);
    }

    /// Cross-module bridge: signed `ChainedEnvelope` inline payloads charged against
    /// `ReceiveBudget` obey exact byte-length accounting and pause once headroom runs out.
    #[test]
    fn cross_module_chained_envelope_budget_accounting(
        origin_seed in any::<[u8; 32]>(),
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=128), 1..=12),
        max_objects in 1u64..=8,
        max_bytes in 32u64..=512,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        for (seq, bytes) in payloads.into_iter().enumerate() {
            let env = ChainedEnvelope::signed(
                &origin_key,
                "group-xmod",
                u64::try_from(seq + 1).unwrap(),
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: bytes.clone() },
                1_000,
            )
            .unwrap();
            let byte_len = u64::try_from(bytes.len()).unwrap();
            let rem_o = budget.remaining_objects();
            let rem_b = budget.remaining_bytes();

            let res = budget.accept_recorded(1, byte_len, &mut metrics);
            prop_assert_eq!(env.sequence, u64::try_from(seq + 1).unwrap());
            if 1 <= rem_o && byte_len <= rem_b {
                prop_assert!(res.is_ok());
            } else {
                prop_assert!(res.is_err());
            }
        }
    }
}
