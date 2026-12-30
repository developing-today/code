//! Property-based audit tests for `id_sync::relay_ingest` (Refs #3796, Refs #2036).
//!
//! Exercises `RelayIngestMetrics` saturating totals, emptiness, basis-point
//! acceptance/refusal rate partitions, windowed `delta_since` additivity and
//! saturation, `ChainedRelayProtocol` builder/boundary-gate/Debug invariants,
//! and `CHAINED_RELAY_ALPN` protocol version pinning.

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

fn arb_metrics_bounded(max_val: u64) -> impl Strategy<Value = RelayIngestMetrics> {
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
    fn metrics_totals_and_emptiness_match_saturating_arithmetic(
        m in arb_metrics_full(),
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

        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();
        prop_assert!(acc <= 10_000);
        prop_assert!(rej <= 10_000);
        if all_zero {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 0);
        }
    }

    #[test]
    fn metrics_rates_partition_within_10000_bps_for_non_saturating_totals(
        m in arb_metrics_bounded(10_000_000_000_u64),
    ) {
        let total = m.total_received();
        let acc = m.acceptance_rate_bps();
        let rej = m.refusal_rate_bps();

        if total == 0 {
            prop_assert_eq!(acc, 0);
            prop_assert_eq!(rej, 0);
        } else {
            let expected_acc =
                u32::try_from((u128::from(m.forwarded) * 10_000) / u128::from(total))
                    .unwrap_or(10_000);
            let expected_rej =
                u32::try_from((u128::from(m.total_refused()) * 10_000) / u128::from(total))
                    .unwrap_or(10_000);
            prop_assert_eq!(acc, expected_acc);
            prop_assert_eq!(rej, expected_rej);
            prop_assert!(acc + rej <= 10_000);

            if m.duplicates == 0 {
                // Two floor divisions can lose at most 1 basis point combined.
                prop_assert!(acc + rej >= 9_999);
            }
            if m.forwarded == total {
                prop_assert_eq!(acc, 10_000);
                prop_assert_eq!(rej, 0);
            }
            if m.total_refused() == total {
                prop_assert_eq!(rej, 10_000);
                prop_assert_eq!(acc, 0);
            }
        }
    }

    #[test]
    fn metrics_delta_since_obeys_identity_additivity_and_reverse_saturation(
        earlier in arb_metrics_bounded(1_000_000_000_u64),
        inc in arb_metrics_bounded(1_000_000_000_u64),
    ) {
        prop_assert!(earlier.delta_since(&earlier).is_empty());
        prop_assert_eq!(earlier.delta_since(&RelayIngestMetrics::default()), earlier);

        let later = RelayIngestMetrics {
            forwarded: earlier.forwarded + inc.forwarded,
            duplicates: earlier.duplicates + inc.duplicates,
            decode_refused: earlier.decode_refused + inc.decode_refused,
            boundary_refused: earlier.boundary_refused + inc.boundary_refused,
            gate_refused: earlier.gate_refused + inc.gate_refused,
        };
        prop_assert_eq!(later.delta_since(&earlier), inc);
        prop_assert!(earlier.delta_since(&later).is_empty());
    }

    #[test]
    fn metrics_delta_since_arbitrary_u64_matches_componentwise_saturating_sub(
        a in arb_metrics_full(),
        b in arb_metrics_full(),
    ) {
        let d = a.delta_since(&b);
        prop_assert_eq!(d.forwarded, a.forwarded.saturating_sub(b.forwarded));
        prop_assert_eq!(d.duplicates, a.duplicates.saturating_sub(b.duplicates));
        prop_assert_eq!(
            d.decode_refused,
            a.decode_refused.saturating_sub(b.decode_refused)
        );
        prop_assert_eq!(
            d.boundary_refused,
            a.boundary_refused.saturating_sub(b.boundary_refused)
        );
        prop_assert_eq!(
            d.gate_refused,
            a.gate_refused.saturating_sub(b.gate_refused)
        );
        prop_assert!(d.forwarded <= a.forwarded);
        prop_assert!(d.duplicates <= a.duplicates);
        prop_assert!(d.decode_refused <= a.decode_refused);
        prop_assert!(d.boundary_refused <= a.boundary_refused);
        prop_assert!(d.gate_refused <= a.gate_refused);
    }

    #[test]
    fn protocol_builder_metrics_and_debug_redaction_invariants(
        relay_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&relay_seed);
        let gate = RelayGate::new(&key, AllowlistFrontier::new());
        let proto = ChainedRelayProtocol::new(gate, NoopSink);

        prop_assert!(!proto.has_boundary_gate());
        prop_assert_eq!(proto.forwarded(), 0);
        prop_assert_eq!(proto.metrics(), RelayIngestMetrics::default());
        prop_assert!(proto.metrics().is_empty());

        let with_bg = proto.clone().with_boundary_gate(Arc::new(DenyBoundary));
        prop_assert!(with_bg.has_boundary_gate());
        prop_assert_eq!(with_bg.forwarded(), 0);
        prop_assert!(with_bg.metrics().is_empty());

        let debug_str = format!("{proto:?}");
        prop_assert!(debug_str.starts_with("ChainedRelayProtocol"));
        prop_assert!(debug_str.len() < 64);
    }
}

#[test]
fn boundary_alpn_and_saturating_rate_limits() -> Result<(), String> {
    if CHAINED_RELAY_ALPN != b"/id-chained-relay/1" {
        return Err(format!(
            "unexpected CHAINED_RELAY_ALPN: {CHAINED_RELAY_ALPN:?}"
        ));
    }

    let empty = RelayIngestMetrics::default();
    if !empty.is_empty()
        || empty.total_received() != 0
        || empty.total_refused() != 0
        || empty.acceptance_rate_bps() != 0
        || empty.refusal_rate_bps() != 0
    {
        return Err(format!("default metrics not zeroed: {empty:?}"));
    }

    let saturated = RelayIngestMetrics {
        forwarded: u64::MAX,
        duplicates: u64::MAX,
        decode_refused: u64::MAX,
        boundary_refused: u64::MAX,
        gate_refused: u64::MAX,
    };
    if saturated.total_refused() != u64::MAX || saturated.total_received() != u64::MAX {
        return Err(format!("expected u64::MAX saturation: {saturated:?}"));
    }
    if saturated.acceptance_rate_bps() > 10_000 || saturated.refusal_rate_bps() > 10_000 {
        return Err("basis-point rates must remain capped at 10_000".to_owned());
    }
    Ok(())
}
