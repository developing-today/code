//! Property-based audit suite for `id_sync::relay_ingest` (Run 1507).
//!
//! Covers `RelayIngestMetrics` saturating totals, basis-point rate bounds, `is_empty`
//! equivalence, and `delta_since` monotonicity/saturation across full `u64` ranges,
//! `CHAINED_RELAY_ALPN` protocol constant, and `ChainedRelayProtocol` initial state,
//! boundary-gate attachment, and `Debug` secret-key redaction.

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

struct DenyAllBoundary;

impl RelayBoundaryGate for DenyAllBoundary {
    fn check_relay(&self, _subject: &str) -> FrameworkOutcome {
        FrameworkOutcome::Deny {
            placement: Vec::new(),
            assurance: Vec::new(),
        }
    }
}

fn arb_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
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

fn arb_small_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        0_u64..1_000_000_u64,
        0_u64..1_000_000_u64,
        0_u64..1_000_000_u64,
        0_u64..1_000_000_u64,
        0_u64..1_000_000_u64,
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
    fn relay_ingest_metrics_totals_and_rates_never_overflow_and_stay_in_bps_bounds(
        m in arb_metrics(),
    ) {
        let refused = m.total_refused();
        let expected_refused = m
            .decode_refused
            .saturating_add(m.boundary_refused)
            .saturating_add(m.gate_refused);
        prop_assert_eq!(refused, expected_refused);

        let received = m.total_received();
        let expected_received = m
            .forwarded
            .saturating_add(m.duplicates)
            .saturating_add(expected_refused);
        prop_assert_eq!(received, expected_received);
        prop_assert_eq!(m.is_empty(), received == 0);

        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();
        prop_assert!(acc <= 10_000);
        prop_assert!(rej <= 10_000);
        if received == 0 {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 0);
        }
    }

    #[test]
    fn relay_ingest_metrics_acceptance_plus_refusal_bps_bounded_by_10000_without_saturation(
        m in arb_small_metrics(),
    ) {
        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();
        prop_assert!(acc + rej <= 10_000);

        if m.total_received() > 0 && m.duplicates == 0 && m.total_refused() == 0 {
            prop_assert_eq!(acc, 10_000);
            prop_assert_eq!(rej, 0);
        }
        if m.total_received() > 0 && m.forwarded == 0 && m.duplicates == 0 {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 10_000);
        }
    }

    #[test]
    fn relay_ingest_metrics_delta_since_satisfies_identity_and_saturation(
        later in arb_metrics(),
        earlier in arb_metrics(),
    ) {
        let self_delta = later.delta_since(&later);
        prop_assert!(self_delta.is_empty());
        prop_assert_eq!(self_delta, RelayIngestMetrics::default());

        let from_zero = later.delta_since(&RelayIngestMetrics::default());
        prop_assert_eq!(from_zero, later);

        let delta = later.delta_since(&earlier);
        prop_assert_eq!(delta.forwarded, later.forwarded.saturating_sub(earlier.forwarded));
        prop_assert_eq!(delta.duplicates, later.duplicates.saturating_sub(earlier.duplicates));
        prop_assert_eq!(
            delta.decode_refused,
            later.decode_refused.saturating_sub(earlier.decode_refused)
        );
        prop_assert_eq!(
            delta.boundary_refused,
            later.boundary_refused.saturating_sub(earlier.boundary_refused)
        );
        prop_assert_eq!(
            delta.gate_refused,
            later.gate_refused.saturating_sub(earlier.gate_refused)
        );
    }

    #[test]
    fn chained_relay_protocol_initial_state_and_debug_redaction(
        seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let secret_hex: String = seed.iter().map(|b| format!("{b:02x}")).collect();
        let gate = RelayGate::new(&key, AllowlistFrontier::new());
        let proto = ChainedRelayProtocol::new(gate, NoopSink);

        prop_assert!(proto.metrics().is_empty());
        prop_assert_eq!(proto.forwarded(), 0);
        prop_assert!(!proto.has_boundary_gate());

        let dbg = format!("{proto:?}");
        prop_assert!(dbg.contains("ChainedRelayProtocol"));
        prop_assert!(!dbg.contains(&secret_hex));

        let with_gate = proto.with_boundary_gate(Arc::new(DenyAllBoundary));
        prop_assert!(with_gate.has_boundary_gate());
        prop_assert!(with_gate.metrics().is_empty());
        prop_assert_eq!(with_gate.forwarded(), 0);
    }
}

#[test]
fn chained_relay_alpn_and_max_u64_metrics_boundary() {
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

    let max_m = RelayIngestMetrics {
        forwarded: u64::MAX,
        duplicates: u64::MAX,
        decode_refused: u64::MAX,
        boundary_refused: u64::MAX,
        gate_refused: u64::MAX,
    };
    assert_eq!(max_m.total_refused(), u64::MAX);
    assert_eq!(max_m.total_received(), u64::MAX);
    assert!(!max_m.is_empty());
    assert_eq!(max_m.acceptance_rate_bps(), 10_000);
    assert_eq!(max_m.refusal_rate_bps(), 10_000);
    assert!(max_m.delta_since(&max_m).is_empty());
}
