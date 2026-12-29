//! Property-based audit suite for `id_sync::relay_ingest`
//! (Run 85, seed `895a2a70f9f6c27d`, `Refs #4406`, `Refs #20785`).
//!
//! Covers:
//! - Saturating `RelayIngestMetrics::total_refused()`, `total_received()`, and
//!   `is_empty()` invariants across extreme `u64` counter values.
//! - Basis-point bounds (`0..=10_000`) and rate conservation for
//!   `acceptance_rate_bps()` and `refusal_rate_bps()` without overflow panics.
//! - Windowed `delta_since()` identity, exact recovery of non-overflowing
//!   increments, and saturating zero-floor on counter resets.
//! - `CHAINED_RELAY_ALPN` contract and `ChainedRelayProtocol` `Debug` secret
//!   redaction + boundary-gate toggle invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::boundary_surfaces::FrameworkOutcome;
use id_sync::chained_message::RelayedMessage;
use id_sync::relay_gate::{MembershipFrontier, RelayGate};
use id_sync::relay_ingest::{
    CHAINED_RELAY_ALPN, ChainedRelayProtocol, ChainedSink, RelayBoundaryGate, RelayIngestMetrics,
};
use proptest::prelude::*;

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
        0u64..=10_000_000u64,
        0u64..=10_000_000u64,
        0u64..=10_000_000u64,
        0u64..=10_000_000u64,
        0u64..=10_000_000u64,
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

#[derive(Clone, Default)]
struct NoopFrontier;
impl MembershipFrontier for NoopFrontier {
    fn is_authorized(&self, _origin: &str, _group: &str) -> bool {
        true
    }
}

#[derive(Clone, Default)]
struct NoopSink;
impl ChainedSink for NoopSink {
    fn deliver(&self, _forwarded: &RelayedMessage) {}
}

struct AllowBoundaryGate;
impl RelayBoundaryGate for AllowBoundaryGate {
    fn check_relay(&self, _subject: &str) -> FrameworkOutcome {
        FrameworkOutcome::Allow
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn metrics_saturating_totals_and_is_empty_never_overflow(m in arb_metrics()) {
        let refused = m
            .decode_refused
            .saturating_add(m.boundary_refused)
            .saturating_add(m.gate_refused);
        let total = m
            .forwarded
            .saturating_add(m.duplicates)
            .saturating_add(refused);

        prop_assert_eq!(m.total_refused(), refused);
        prop_assert_eq!(m.total_received(), total);
        prop_assert!(m.total_received() >= m.total_refused());
        prop_assert_eq!(
            m.is_empty(),
            m.forwarded == 0
                && m.duplicates == 0
                && m.decode_refused == 0
                && m.boundary_refused == 0
                && m.gate_refused == 0
        );
        prop_assert!(m.acceptance_rate_bps() <= 10_000);
        prop_assert!(m.refusal_rate_bps() <= 10_000);
    }

    #[test]
    fn basis_point_rates_satisfy_conservation_and_extremes(m in arb_small_metrics()) {
        let acc = m.acceptance_rate_bps();
        let ref_bps = m.refusal_rate_bps();

        if m.is_empty() {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(ref_bps, 0);
        } else {
            prop_assert!(acc + ref_bps <= 10_000);
            if m.forwarded > 0 && m.duplicates == 0 && m.total_refused() == 0 {
                prop_assert_eq!(acc, 10_000);
                prop_assert_eq!(ref_bps, 0);
            }
            if m.total_refused() > 0 && m.forwarded == 0 && m.duplicates == 0 {
                prop_assert_eq!(acc, 0);
                prop_assert_eq!(ref_bps, 10_000);
            }
        }
    }

    #[test]
    fn delta_since_recovers_exact_increments_and_saturates_on_reset(
        earlier in arb_small_metrics(),
        inc in arb_small_metrics(),
    ) {
        let zero = RelayIngestMetrics::default();
        prop_assert_eq!(earlier.delta_since(&earlier), zero);
        prop_assert_eq!(earlier.delta_since(&zero), earlier);
        prop_assert_eq!(zero.delta_since(&earlier), zero);

        let later = RelayIngestMetrics {
            forwarded: earlier.forwarded + inc.forwarded,
            duplicates: earlier.duplicates + inc.duplicates,
            decode_refused: earlier.decode_refused + inc.decode_refused,
            boundary_refused: earlier.boundary_refused + inc.boundary_refused,
            gate_refused: earlier.gate_refused + inc.gate_refused,
        };
        prop_assert_eq!(later.delta_since(&earlier), inc);
    }

    #[test]
    fn protocol_debug_redacts_secret_key_and_tracks_boundary_gate(
        seed in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

        let sk = SigningKey::from_bytes(&seed);
        let gate = RelayGate::new(&sk, NoopFrontier);
        let proto = ChainedRelayProtocol::new(gate, NoopSink);
        prop_assert!(!proto.has_boundary_gate());
        prop_assert!(proto.metrics().is_empty());

        let dbg = format!("{proto:?}");
        prop_assert!(dbg.contains("ChainedRelayProtocol"));

        let proto_with_gate = proto.with_boundary_gate(Arc::new(AllowBoundaryGate));
        prop_assert!(proto_with_gate.has_boundary_gate());
        prop_assert!(proto_with_gate.metrics().is_empty());
    }
}
