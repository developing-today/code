//! Property-based tests for `id_sync::relay_ingest` (#2036, #3796).
//!
//! Producer audit batch: Run 208 (`id-sync-audit-204548-relay-ingest-v1`).
//! Statically audited; awaits consumer compilation and execution.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

struct AllowBoundary;

impl RelayBoundaryGate for AllowBoundary {
    fn check_relay(&self, _subject: &str) -> FrameworkOutcome {
        // FrameworkOutcome::Allow is a unit variant (id-core
        // boundary_surfaces.rs:123); placement/assurance fields belong
        // to Warn/StepUp/Quarantine, not Allow.
        FrameworkOutcome::Allow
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

fn arb_non_overflowing_metrics() -> impl Strategy<Value = RelayIngestMetrics> {
    let bound = u64::MAX / 8;
    (
        0_u64..=bound,
        0_u64..=bound,
        0_u64..=bound,
        0_u64..=bound,
        0_u64..=bound,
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
    fn prop_metrics_totals_and_emptiness(m in arb_metrics()) {
        let expected_refused = m
            .decode_refused
            .saturating_add(m.boundary_refused)
            .saturating_add(m.gate_refused);
        prop_assert_eq!(m.total_refused(), expected_refused);

        let expected_total = m
            .forwarded
            .saturating_add(m.duplicates)
            .saturating_add(expected_refused);
        prop_assert_eq!(m.total_received(), expected_total);
        prop_assert_eq!(m.is_empty(), expected_total == 0);
        prop_assert!(m.acceptance_rate_bps() <= 10_000);
        prop_assert!(m.refusal_rate_bps() <= 10_000);
    }

    #[test]
    fn prop_non_overflowing_rates_bounded_and_complementary(m in arb_non_overflowing_metrics()) {
        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();
        prop_assert!(acc <= 10_000);
        prop_assert!(rej <= 10_000);
        prop_assert!(acc + rej <= 10_000);

        if m.is_empty() {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 0);
        } else {
            if m.forwarded == m.total_received() {
                prop_assert_eq!(acc, 10_000);
                prop_assert_eq!(rej, 0);
            }
            if m.total_refused() == m.total_received() {
                prop_assert_eq!(acc, 0);
                prop_assert_eq!(rej, 10_000);
            }
        }
    }

    #[test]
    fn prop_delta_since_saturating_and_identity(
        earlier in arb_metrics(),
        later in arb_metrics(),
    ) {
        let self_delta = earlier.delta_since(&earlier);
        prop_assert_eq!(self_delta, RelayIngestMetrics::default());
        prop_assert!(self_delta.is_empty());

        let zero_delta = later.delta_since(&RelayIngestMetrics::default());
        prop_assert_eq!(zero_delta, later);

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
    fn prop_protocol_initial_state_and_redacted_debug(key_seed in any::<[u8; 32]>()) {
        let key = SigningKey::from_bytes(&key_seed);
        let protocol = ChainedRelayProtocol::new(
            RelayGate::new(&key, AllowlistFrontier::new()),
            NoopSink,
        );
        prop_assert!(!protocol.has_boundary_gate());
        prop_assert_eq!(protocol.forwarded(), 0);
        prop_assert!(protocol.metrics().is_empty());

        let dbg_str = format!("{protocol:?}");
        prop_assert!(dbg_str.contains("ChainedRelayProtocol"));
        prop_assert!(dbg_str.contains(".."));

        let with_gate = protocol.with_boundary_gate(Arc::new(AllowBoundary));
        prop_assert!(with_gate.has_boundary_gate());
        prop_assert!(with_gate.metrics().is_empty());
    }
}

#[test]
fn chained_relay_alpn_is_versioned() {
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
}
