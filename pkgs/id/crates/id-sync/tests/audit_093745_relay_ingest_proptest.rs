//! Property-based audit tests for `id_sync::relay_ingest`.
//!
//! Covers `RelayIngestMetrics` saturation arithmetic, basis-point bounds
//! and non-saturating partition invariants, windowed `delta_since`
//! monotonicity, and `ChainedRelayProtocol` constructor/Debug redaction
//! and boundary-gate state.

#![allow(clippy::unwrap_used, clippy::expect_used)]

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

fn arb_metrics_full() -> impl Strategy<Value = RelayIngestMetrics> {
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

fn arb_metrics_bounded() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        0u64..=1_000_000_000u64,
        0u64..=1_000_000_000u64,
        0u64..=1_000_000_000u64,
        0u64..=1_000_000_000u64,
        0u64..=1_000_000_000u64,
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
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn metrics_totals_and_empty_flag_are_consistent_across_full_u64_range(
        m in arb_metrics_full()
    ) {
        let expected_refused = m
            .decode_refused
            .saturating_add(m.boundary_refused)
            .saturating_add(m.gate_refused);
        let expected_total = m
            .forwarded
            .saturating_add(m.duplicates)
            .saturating_add(expected_refused);

        prop_assert_eq!(m.total_refused(), expected_refused);
        prop_assert_eq!(m.total_received(), expected_total);

        let all_zero = m.forwarded == 0
            && m.duplicates == 0
            && m.decode_refused == 0
            && m.boundary_refused == 0
            && m.gate_refused == 0;
        prop_assert_eq!(m.is_empty(), all_zero);

        prop_assert!(m.acceptance_rate_bps() <= 10_000);
        prop_assert!(m.refusal_rate_bps() <= 10_000);
        if all_zero {
            prop_assert_eq!(m.acceptance_rate_bps(), 0);
            prop_assert_eq!(m.refusal_rate_bps(), 0);
        }
    }

    #[test]
    fn metrics_bps_rates_partition_non_saturating_totals(
        m in arb_metrics_bounded()
    ) {
        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();
        prop_assert!(acc <= 10_000);
        prop_assert!(rej <= 10_000);
        prop_assert!(acc + rej <= 10_000);

        if m.duplicates == 0 && !m.is_empty() {
            prop_assert!(acc + rej >= 9_999);
            prop_assert!(acc + rej <= 10_000);
        }
        if m.forwarded > 0 && m.duplicates == 0 && m.total_refused() == 0 {
            prop_assert_eq!(acc, 10_000);
            prop_assert_eq!(rej, 0);
        }
        if m.forwarded == 0 && m.duplicates == 0 && m.total_refused() > 0 {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 10_000);
        }
    }

    #[test]
    fn metrics_delta_since_is_self_zero_exact_on_increments_and_monotone(
        earlier in arb_metrics_bounded(),
        inc in arb_metrics_bounded(),
        other in arb_metrics_full(),
    ) {
        prop_assert_eq!(earlier.delta_since(&earlier), RelayIngestMetrics::default());
        prop_assert!(earlier.delta_since(&earlier).is_empty());

        let later = RelayIngestMetrics {
            forwarded: earlier.forwarded + inc.forwarded,
            duplicates: earlier.duplicates + inc.duplicates,
            decode_refused: earlier.decode_refused + inc.decode_refused,
            boundary_refused: earlier.boundary_refused + inc.boundary_refused,
            gate_refused: earlier.gate_refused + inc.gate_refused,
        };
        prop_assert_eq!(later.delta_since(&earlier), inc);

        let diff = other.delta_since(&earlier);
        prop_assert!(diff.total_received() <= other.total_received());
        prop_assert!(diff.total_refused() <= other.total_refused());
    }

    #[test]
    fn chained_relay_protocol_starts_empty_tracks_boundary_gate_and_redacts_debug(
        key_bytes in prop::array::uniform32(any::<u8>()),
        install_boundary in any::<bool>(),
    ) {
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");

        let signing_key = SigningKey::from_bytes(&key_bytes);
        let gate = RelayGate::new(&signing_key, AllowlistFrontier::new());
        let proto = ChainedRelayProtocol::new(gate, NoopSink);

        prop_assert_eq!(proto.forwarded(), 0);
        prop_assert!(proto.metrics().is_empty());
        prop_assert!(!proto.has_boundary_gate());

        let proto = if install_boundary {
            proto.with_boundary_gate(Arc::new(DenyBoundary))
        } else {
            proto
        };
        prop_assert_eq!(proto.has_boundary_gate(), install_boundary);

        let debug_str = format!("{proto:?}");
        prop_assert_eq!(debug_str, "ChainedRelayProtocol { .. }");
    }
}

#[test]
fn metrics_saturation_boundary_never_panics_or_exceeds_ten_thousand_bps() {
    let saturated = RelayIngestMetrics {
        forwarded: u64::MAX,
        duplicates: u64::MAX,
        decode_refused: u64::MAX,
        boundary_refused: u64::MAX,
        gate_refused: u64::MAX,
    };
    assert_eq!(saturated.total_refused(), u64::MAX);
    assert_eq!(saturated.total_received(), u64::MAX);
    assert_eq!(saturated.acceptance_rate_bps(), 10_000);
    assert_eq!(saturated.refusal_rate_bps(), 10_000);
}
