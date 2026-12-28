//! Property-based audit suite for `id_sync::relay_ingest` (Run 73, Refs #4406).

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

fn metrics_strategy() -> impl Strategy<Value = RelayIngestMetrics> {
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

fn bounded_metrics_strategy() -> impl Strategy<Value = RelayIngestMetrics> {
    (
        0_u64..=1_000_000_u64,
        0_u64..=1_000_000_u64,
        0_u64..=1_000_000_u64,
        0_u64..=1_000_000_u64,
        0_u64..=1_000_000_u64,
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
    /// Across arbitrary `u64` counter values (including `u64::MAX` saturation),
    /// `RelayIngestMetrics` totals never panic, rates stay within `0..=10_000` bps,
    /// and `is_empty()` holds iff `total_received() == 0`.
    #[test]
    fn metrics_totals_rates_and_bounds_hold_for_arbitrary_counters(
        m in metrics_strategy(),
    ) {
        let refused = m.total_refused();
        let received = m.total_received();
        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();

        prop_assert!(refused <= received);
        prop_assert!(acc <= 10_000);
        prop_assert!(rej <= 10_000);
        prop_assert_eq!(m.is_empty(), received == 0);
        if received == 0 {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 0);
        }
    }

    /// For non-saturating counters, `acceptance_rate_bps + refusal_rate_bps <= 10_000`
    /// and equals `10_000` (within rounding of 1 bps) whenever `duplicates == 0` and `total > 0`.
    #[test]
    fn non_saturating_rates_sum_within_ten_thousand_bps(
        m in bounded_metrics_strategy(),
    ) {
        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();
        prop_assert!(acc.saturating_add(rej) <= 10_000);

        if m.duplicates == 0 && m.total_received() > 0 {
            // Integer floor division on two terms can lose at most 1 bps.
            prop_assert!(acc + rej >= 9_999);
            prop_assert!(acc + rej <= 10_000);
        }
    }

    /// `delta_since` recovers exact non-negative window increments, saturates cleanly
    /// to zero on reversed snapshots, and is always empty for self-difference.
    #[test]
    fn delta_since_is_saturating_and_recovers_exact_window_increments(
        earlier in bounded_metrics_strategy(),
        inc in bounded_metrics_strategy(),
    ) {
        let later = RelayIngestMetrics {
            forwarded: earlier.forwarded + inc.forwarded,
            duplicates: earlier.duplicates + inc.duplicates,
            decode_refused: earlier.decode_refused + inc.decode_refused,
            boundary_refused: earlier.boundary_refused + inc.boundary_refused,
            gate_refused: earlier.gate_refused + inc.gate_refused,
        };

        prop_assert_eq!(later.delta_since(&earlier), inc);
        prop_assert!(earlier.delta_since(&later).is_empty());
        prop_assert!(earlier.delta_since(&earlier).is_empty());
    }

    /// `ChainedRelayProtocol` starts with empty metrics and zero forwards, toggles
    /// `has_boundary_gate()`, exposes the v1 ALPN, and redacts secret key material in `Debug`.
    #[test]
    fn protocol_constructor_debug_redaction_and_boundary_gate_flag(
        secret_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&secret_seed);
        let protocol = ChainedRelayProtocol::new(
            RelayGate::new(&key, AllowlistFrontier::new()),
            NoopSink,
        );

        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
        prop_assert!(!protocol.has_boundary_gate());
        prop_assert_eq!(protocol.forwarded(), 0);
        prop_assert!(protocol.metrics().is_empty());

        let dbg_str = format!("{protocol:?}");
        prop_assert!(dbg_str.contains("ChainedRelayProtocol"));
        // Redacted Debug must not dump raw secret key bytes.
        let secret_debug = format!("{secret_seed:?}");
        prop_assert!(!dbg_str.contains(&secret_debug));

        let with_gate = protocol.with_boundary_gate(Arc::new(DenyBoundary));
        prop_assert!(with_gate.has_boundary_gate());
        prop_assert!(with_gate.metrics().is_empty());
    }
}
