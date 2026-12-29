//! Property-based tests for `id_sync::relay_ingest` covering
//! `RelayIngestMetrics` saturating arithmetic invariants, `CHAINED_RELAY_ALPN`
//! stability, and `ChainedRelayProtocol` builder, boundary-gate attachment,
//! and secret-redacting `Debug` formatting (#4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::boundary_surfaces::FrameworkOutcome;
use id_sync::chained_message::RelayedMessage;
/// Local copy of the crate's `pub(crate)` hex encoder (identical
/// algorithm): lower-case hex, two characters per byte. The module is
/// crate-private, so the test carries its own copy.
fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    encoded
}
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

#[test]
fn chained_relay_alpn_matches_v1_contract() {
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RelayIngestMetrics::total_refused` and `total_received` match exact
    /// u128 sums clamped to `u64::MAX`, never overflow, and stay monotonic.
    #[test]
    fn relay_ingest_metrics_saturating_totals_and_monotonicity(
        forwarded in prop_oneof![any::<u64>(), Just(0u64), Just(u64::MAX)],
        duplicates in prop_oneof![any::<u64>(), Just(0u64), Just(u64::MAX)],
        decode_refused in prop_oneof![any::<u64>(), Just(0u64), Just(u64::MAX)],
        boundary_refused in prop_oneof![any::<u64>(), Just(0u64), Just(u64::MAX)],
        gate_refused in prop_oneof![any::<u64>(), Just(0u64), Just(u64::MAX)],
    ) {
        let m = RelayIngestMetrics {
            forwarded,
            duplicates,
            decode_refused,
            boundary_refused,
            gate_refused,
        };

        let refused_u128 = u128::from(decode_refused)
            + u128::from(boundary_refused)
            + u128::from(gate_refused);
        let expected_refused = u64::try_from(refused_u128).unwrap_or(u64::MAX);
        prop_assert_eq!(m.total_refused(), expected_refused);

        let received_u128 = u128::from(forwarded)
            + u128::from(duplicates)
            + u128::from(expected_refused);
        let expected_received = u64::try_from(received_u128).unwrap_or(u64::MAX);
        prop_assert_eq!(m.total_received(), expected_received);

        prop_assert!(m.total_refused() >= decode_refused);
        prop_assert!(m.total_refused() >= boundary_refused);
        prop_assert!(m.total_refused() >= gate_refused);
        prop_assert!(m.total_received() >= forwarded);
        prop_assert!(m.total_received() >= duplicates);
        prop_assert!(m.total_received() >= m.total_refused());
    }

    /// `ChainedRelayProtocol` starts with zero metrics and no boundary gate,
    /// reflects `with_boundary_gate`, and redacts secret key bytes in `Debug`.
    #[test]
    fn chained_relay_protocol_builder_and_debug_redaction(
        key_seed in any::<[u8; 32]>(),
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let secret_hex = hex_encode(&sk.to_bytes());
        let gate = RelayGate::new(&sk, NoopFrontier);
        let proto = ChainedRelayProtocol::new(gate, NoopSink);

        prop_assert!(!proto.has_boundary_gate());
        prop_assert_eq!(proto.metrics(), RelayIngestMetrics::default());
        prop_assert_eq!(proto.metrics().total_received(), 0);
        prop_assert_eq!(proto.metrics().total_refused(), 0);

        let dbg_str = format!("{proto:?}");
        prop_assert!(dbg_str.contains("ChainedRelayProtocol"));
        prop_assert!(!dbg_str.contains(&secret_hex));

        let with_gate = proto.with_boundary_gate(Arc::new(AllowBoundary));
        prop_assert!(with_gate.has_boundary_gate());
        let dbg_with_gate = format!("{with_gate:?}");
        prop_assert!(!dbg_with_gate.contains(&secret_hex));
    }
}
