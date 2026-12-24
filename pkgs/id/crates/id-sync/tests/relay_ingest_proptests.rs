//! Property-based tests for `id_sync::relay_ingest` covering
//! `RelayIngestMetrics` saturating totals and decomposition invariants,
//! `CHAINED_RELAY_ALPN` stability, and `ChainedRelayProtocol` builder,
//! boundary-gate attachment, and secret-redacting `Debug` formatting
//! (Refs #4406, Refs #20785).

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::boundary_surfaces::FrameworkOutcome;
use id_sync::chained_message::RelayedMessage;
use id_sync::relay_gate::{MembershipFrontier, RelayGate};
use id_sync::relay_ingest::{
    CHAINED_RELAY_ALPN, ChainedRelayProtocol, ChainedSink, RelayBoundaryGate, RelayIngestMetrics,
};
use proptest::prelude::*;

#[derive(Clone, Default)]
struct NoopFrontier;

impl MembershipFrontier for NoopFrontier {
    fn is_authorized(&self, _peer_id: &str, _group_id: &str) -> bool {
        true
    }
}

#[derive(Clone, Default)]
struct NoopSink;

impl ChainedSink for NoopSink {
    fn deliver(&self, _forwarded: &RelayedMessage) {}
}

struct AllowBoundary;

impl RelayBoundaryGate for AllowBoundary {
    fn check_relay(&self, _subject: &str) -> FrameworkOutcome {
        FrameworkOutcome::Allow
    }
}

proptest! {
    #[test]
    fn metrics_total_refused_and_total_received_match_saturating_sums(
        forwarded in any::<u64>(),
        duplicates in any::<u64>(),
        decode_refused in any::<u64>(),
        boundary_refused in any::<u64>(),
        gate_refused in any::<u64>(),
    ) {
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
        prop_assert!(m.total_refused() >= m.decode_refused);
        prop_assert!(m.total_refused() >= m.boundary_refused);
        prop_assert!(m.total_refused() >= m.gate_refused);
    }

    #[test]
    fn metrics_small_values_are_exact_and_monotonic(
        forwarded in 0_u64..1_000_000_u64,
        duplicates in 0_u64..1_000_000_u64,
        decode_refused in 0_u64..1_000_000_u64,
        boundary_refused in 0_u64..1_000_000_u64,
        gate_refused in 0_u64..1_000_000_u64,
        bump in 1_u64..1_000_u64,
    ) {
        let base = RelayIngestMetrics {
            forwarded,
            duplicates,
            decode_refused,
            boundary_refused,
            gate_refused,
        };
        prop_assert_eq!(
            base.total_refused(),
            decode_refused + boundary_refused + gate_refused
        );
        prop_assert_eq!(
            base.total_received(),
            forwarded + duplicates + base.total_refused()
        );

        let mut bumped = base;
        bumped.gate_refused += bump;
        prop_assert_eq!(bumped.total_refused(), base.total_refused() + bump);
        prop_assert_eq!(bumped.total_received(), base.total_received() + bump);
    }

    #[test]
    fn metrics_default_is_all_zeros_and_alpn_is_v1(_unused in 0_u8..1_u8) {
        let zero = RelayIngestMetrics::default();
        prop_assert_eq!(zero.forwarded, 0);
        prop_assert_eq!(zero.duplicates, 0);
        prop_assert_eq!(zero.decode_refused, 0);
        prop_assert_eq!(zero.boundary_refused, 0);
        prop_assert_eq!(zero.gate_refused, 0);
        prop_assert_eq!(zero.total_refused(), 0);
        prop_assert_eq!(zero.total_received(), 0);
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
    }

    #[test]
    fn chained_relay_protocol_builder_metrics_and_debug_redaction(seed in any::<[u8; 32]>()) {
        let signing_key = SigningKey::from_bytes(&seed);
        let gate = RelayGate::new(&signing_key, NoopFrontier);
        let proto = ChainedRelayProtocol::new(gate, NoopSink);

        prop_assert!(!proto.has_boundary_gate());
        prop_assert_eq!(proto.metrics(), RelayIngestMetrics::default());

        // Debug output must name the type and never expose the raw secret key bytes.
        let dbg_out = format!("{proto:?}");
        prop_assert!(dbg_out.contains("ChainedRelayProtocol"));
        let seed_hex: String = seed.iter().map(|b| format!("{b:02x}")).collect();
        prop_assert!(!dbg_out.contains(&seed_hex));

        let with_gate = proto.with_boundary_gate(Arc::new(AllowBoundary));
        prop_assert!(with_gate.has_boundary_gate());
        prop_assert_eq!(with_gate.metrics(), RelayIngestMetrics::default());
    }
}
