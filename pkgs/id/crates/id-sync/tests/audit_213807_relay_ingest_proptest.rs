#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::relay_ingest` (#2036, #3796).
//!
//! Covers:
//! - `RelayIngestMetrics` saturating totals (`total_refused`, `total_received`) and `is_empty`
//! - `acceptance_rate_bps` and `refusal_rate_bps` range and non-overflowing sum invariants
//! - `delta_since` monotonicity, identity, and saturating-zero behavior on reversed snapshots
//! - `CHAINED_RELAY_ALPN`, `ChainedRelayProtocol` construction, boundary-gate wiring, and `Debug` redaction

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::boundary_surfaces::FrameworkOutcome;
use id_sync::chained_message::RelayedMessage;
use id_sync::relay_gate::{AllowlistFrontier, RelayGate};
use id_sync::relay_ingest::{
    CHAINED_RELAY_ALPN, ChainedRelayProtocol, ChainedSink, RelayBoundaryGate, RelayIngestMetrics,
};
use proptest::prelude::*;

#[derive(Clone, Default)]
struct NoopSink;

impl ChainedSink for NoopSink {
    fn deliver(&self, _forwarded: &RelayedMessage) {}
}

struct DenyBoundary;

impl RelayBoundaryGate for DenyBoundary {
    fn check_relay(&self, _subject: &str) -> FrameworkOutcome {
        FrameworkOutcome::Deny {
            placement: Vec::new(),
            assurance: Vec::new(),
        }
    }
}

fn arb_metrics(max_val: u64) -> impl Strategy<Value = RelayIngestMetrics> {
    (
        0_u64..=max_val,
        0_u64..=max_val,
        0_u64..=max_val,
        0_u64..=max_val,
        0_u64..=max_val,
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

proptest! {
    #[test]
    fn metrics_totals_and_emptiness_saturate_cleanly(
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
        let expected_total = forwarded
            .saturating_add(duplicates)
            .saturating_add(expected_refused);

        prop_assert_eq!(m.total_refused(), expected_refused);
        prop_assert_eq!(m.total_received(), expected_total);
        prop_assert_eq!(m.is_empty(), expected_total == 0);
        prop_assert!(m.acceptance_rate_bps() <= 10_000);
        prop_assert!(m.refusal_rate_bps() <= 10_000);
    }

    #[test]
    fn metrics_bps_rates_stay_bounded_and_consistent_without_saturation(
        m in arb_metrics(1_000_000_000),
    ) {
        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();
        prop_assert!(acc <= 10_000);
        prop_assert!(rej <= 10_000);
        prop_assert!(acc + rej <= 10_000);

        if m.is_empty() {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 0);
        } else if m.forwarded == m.total_received() {
            prop_assert_eq!(acc, 10_000);
            prop_assert_eq!(rej, 0);
        } else if m.total_refused() == m.total_received() {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 10_000);
        }
    }

    #[test]
    fn metrics_delta_since_recovers_exact_increment_and_saturates_when_reversed(
        earlier in arb_metrics(1_000_000),
        inc in arb_metrics(1_000_000),
    ) {
        let later = RelayIngestMetrics {
            forwarded: earlier.forwarded + inc.forwarded,
            duplicates: earlier.duplicates + inc.duplicates,
            decode_refused: earlier.decode_refused + inc.decode_refused,
            boundary_refused: earlier.boundary_refused + inc.boundary_refused,
            gate_refused: earlier.gate_refused + inc.gate_refused,
        };

        prop_assert_eq!(later.delta_since(&earlier), inc);
        prop_assert!(earlier.delta_since(&earlier).is_empty());
        prop_assert!(earlier.delta_since(&later).is_empty());
    }

    #[test]
    fn chained_relay_protocol_initial_state_boundary_wiring_and_debug_redaction(
        secret in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

        let key = SigningKey::from_bytes(&secret);
        let gate = RelayGate::new(&key, AllowlistFrontier::new());
        let protocol = ChainedRelayProtocol::new(gate, NoopSink);

        prop_assert!(!protocol.has_boundary_gate());
        prop_assert_eq!(protocol.forwarded(), 0);
        prop_assert!(protocol.metrics().is_empty());

        let with_gate = protocol.with_boundary_gate(Arc::new(DenyBoundary));
        prop_assert!(with_gate.has_boundary_gate());
        prop_assert_eq!(with_gate.forwarded(), 0);
        prop_assert!(with_gate.metrics().is_empty());

        let debug_str = format!("{with_gate:?}");
        prop_assert!(debug_str.contains("ChainedRelayProtocol"));
        let secret_hex: String = secret.iter().map(|b| format!("{b:02x}")).collect();
        prop_assert!(!debug_str.contains(&secret_hex));
    }
}
