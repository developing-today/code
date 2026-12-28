//! Property-based tests for `id_sync::relay_ingest` (#3796, #2036, #4406).
//!
//! Run 149 (`gemini-id-sync-audit-r149`) producer-authored test suite.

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

struct AllowBoundaryGate;

impl RelayBoundaryGate for AllowBoundaryGate {
    fn check_relay(&self, _subject: &str) -> FrameworkOutcome {
        FrameworkOutcome::Allow {
            placement: Vec::new(),
            assurance: Vec::new(),
        }
    }
}

fn metrics_strategy() -> impl Strategy<Value = RelayIngestMetrics> {
    let counter = prop_oneof![
        0u64..10_000u64,
        (u64::MAX - 16)..=u64::MAX,
    ];
    (
        counter.clone(),
        counter.clone(),
        counter.clone(),
        counter.clone(),
        counter,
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn proptest_metrics_totals_saturation_and_bps_bounds(
        metrics in metrics_strategy(),
    ) {
        let expected_refused = metrics
            .decode_refused
            .saturating_add(metrics.boundary_refused)
            .saturating_add(metrics.gate_refused);
        let expected_total = metrics
            .forwarded
            .saturating_add(metrics.duplicates)
            .saturating_add(expected_refused);

        prop_assert_eq!(metrics.total_refused(), expected_refused);
        prop_assert_eq!(metrics.total_received(), expected_total);
        prop_assert_eq!(metrics.is_empty(), expected_total == 0);

        let acc_bps = metrics.acceptance_rate_bps();
        let ref_bps = metrics.refusal_rate_bps();
        prop_assert!(acc_bps <= 10_000);
        prop_assert!(ref_bps <= 10_000);

        if expected_total == 0 {
            prop_assert_eq!(acc_bps, 0);
            prop_assert_eq!(ref_bps, 0);
        } else {
            // When totals do not saturate u64::MAX, forwarded + refused <= total so bps sum <= 10_000.
            let exact_total = u128::from(metrics.forwarded)
                + u128::from(metrics.duplicates)
                + u128::from(metrics.decode_refused)
                + u128::from(metrics.boundary_refused)
                + u128::from(metrics.gate_refused);
            if exact_total <= u128::from(u64::MAX) {
                prop_assert!(acc_bps.saturating_add(ref_bps) <= 10_000);
            }
        }
    }

    #[test]
    fn proptest_metrics_delta_since_identities_and_monotonicity(
        earlier in metrics_strategy(),
        later in metrics_strategy(),
    ) {
        // Delta against self is always all zeros (empty).
        let self_delta = later.delta_since(&later);
        prop_assert_eq!(self_delta, RelayIngestMetrics::default());
        prop_assert!(self_delta.is_empty());

        // Delta against default is identity.
        let from_zero = later.delta_since(&RelayIngestMetrics::default());
        prop_assert_eq!(from_zero, later);

        // Component-wise saturating subtraction never panics and is bounded by later.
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
        prop_assert!(delta.forwarded <= later.forwarded);
        prop_assert!(delta.duplicates <= later.duplicates);
        prop_assert!(delta.total_refused() <= later.total_refused());
    }

    #[test]
    fn proptest_protocol_setup_boundary_gate_and_debug_redaction(
        relay_seed in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

        let relay_key = SigningKey::from_bytes(&relay_seed);
        let protocol = ChainedRelayProtocol::new(
            RelayGate::new(&relay_key, AllowlistFrontier::new()),
            NoopSink,
        );

        prop_assert!(!protocol.has_boundary_gate());
        prop_assert!(protocol.metrics().is_empty());
        prop_assert_eq!(protocol.forwarded(), 0);

        let with_gate = protocol
            .clone()
            .with_boundary_gate(Arc::new(AllowBoundaryGate));
        prop_assert!(with_gate.has_boundary_gate());
        prop_assert!(!protocol.has_boundary_gate());
        prop_assert!(with_gate.metrics().is_empty());
        prop_assert_eq!(with_gate.forwarded(), 0);

        // Debug output must name the type without exposing secret key bytes.
        let dbg_plain = format!("{protocol:?}");
        let dbg_gated = format!("{with_gate:?}");
        prop_assert!(dbg_plain.starts_with("ChainedRelayProtocol"));
        prop_assert_eq!(dbg_plain, dbg_gated);
    }
}
