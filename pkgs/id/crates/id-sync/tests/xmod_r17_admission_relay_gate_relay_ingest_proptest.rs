//! Cross-module property-based tests for `admission`, `relay_gate`, and `relay_ingest`
//! (Run 17 audit slice: `admission+relay_gate+relay_ingest`).

use ed25519_dalek::SigningKey;
use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, SYNC_DOMAIN};
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn hex_encode_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn relay_gate_allowlist_forward_dedupe_and_tamper_invariants(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,24}",
        seq in any::<u64>(),
        payload in proptest::collection::vec(any::<u8>(), 0..=128),
        at_ms in 1_u64..=10_000_000_u64,
    ) {
        prop_assume!(origin_seed != relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_hex = hex_encode_bytes(&origin_key.verifying_key().to_bytes());

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            at_ms,
        )
        .map_err(|err| TestCaseError::fail(format!("ChainedEnvelope::signed failed: {err}")))?;
        let orig_id = env
            .message_id()
            .map_err(|err| TestCaseError::fail(format!("message_id failed: {err}")))?;
        let msg = RelayedMessage::new(env.clone());

        // Unauthorized frontier refuses with NotAuthorized.
        let mut empty_gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        let refused = empty_gate.decide(&msg, at_ms.saturating_add(1));
        prop_assert!(matches!(
            refused,
            GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
        ), "expected NotAuthorized");

        // Authorized frontier forwards once, preserves message_id, and appends one hop.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_hex);
        let mut gate = RelayGate::new(&relay_key, frontier);

        let forwarded = match gate.decide(&msg, at_ms.saturating_add(2)) {
            GateDecision::Forward(fwd) => fwd,
            GateDecision::Refuse(reason) => {
                return Err(TestCaseError::fail(format!(
                    "expected Forward, got Refuse({reason})"
                )));
            }
        };
        let fwd_id = forwarded
            .message_id()
            .map_err(|err| TestCaseError::fail(format!("forwarded message_id failed: {err}")))?;
        prop_assert_eq!(fwd_id, orig_id);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);

        // Immediate replay is refused as Duplicate.
        prop_assert_eq!(
            gate.decide(&msg, at_ms.saturating_add(3)),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );

        // Tampered envelope is refused as InvalidEnvelope before authorization/dedupe.
        let mut tampered_env = env;
        tampered_env.sequence = tampered_env.sequence.wrapping_add(1);
        let tampered_decision = gate.decide(&RelayedMessage::new(tampered_env), at_ms.saturating_add(4));
        prop_assert!(matches!(
            tampered_decision,
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));
    }

    #[test]
    fn relay_gate_dedupe_capacity_and_eviction_bounds(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        cap in 1_usize..=6_usize,
        extra in 1_usize..=6_usize,
    ) {
        prop_assume!(origin_seed != relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_hex = hex_encode_bytes(&origin_key.verifying_key().to_bytes());

        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp-cap", &origin_hex);
        let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier, cap);
        prop_assert_eq!(gate.dedupe_capacity(), cap);

        let total = cap + extra;
        let mut prev_evicted = 0_u64;
        for idx in 0..total {
            let env = ChainedEnvelope::signed(
                &origin_key,
                "grp-cap",
                idx as u64,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![idx as u8] },
                10_000 + idx as u64,
            )
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
            let decision = gate.decide(&RelayedMessage::new(env), 20_000 + idx as u64);
            prop_assert!(matches!(decision, GateDecision::Forward(_)));
            prop_assert!(gate.dedupe_len() <= cap);
            prop_assert_eq!(gate.forwarded(), gate.dedupe_len());
            let evicted = gate.evicted_count();
            prop_assert!(evicted >= prev_evicted);
            prev_evicted = evicted;
        }
        prop_assert_eq!(gate.evicted_count(), extra as u64);
    }

    #[test]
    fn relay_gate_hop_cap_enforced_across_distinct_relays(
        origin_seed in any::<[u8; 32]>(),
        max_hops in 1_usize..=3_usize,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let origin_hex = hex_encode_bytes(&origin_key.verifying_key().to_bytes());

        let env = ChainedEnvelope::signed(
            &origin_key,
            "grp-hops",
            0,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: b"hop-test".to_vec() },
            5_000,
        )
        .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        let mut current = RelayedMessage::new(env);

        for hop in 0..max_hops {
            let mut relay_bytes = [0_u8; 32];
            relay_bytes[0] = (hop as u8).wrapping_add(10);
            relay_bytes[31] = 0x5A;
            let relay_key = SigningKey::from_bytes(&relay_bytes);
            let mut frontier = AllowlistFrontier::new();
            frontier.allow("grp-hops", &origin_hex);
            let mut gate = RelayGate::with_max_hops(&relay_key, frontier, max_hops);
            current = match gate.decide(&current, 6_000 + hop as u64) {
                GateDecision::Forward(fwd) => fwd,
                GateDecision::Refuse(reason) => {
                    return Err(TestCaseError::fail(format!(
                        "hop {hop} unexpectedly refused: {reason}"
                    )));
                }
            };
            prop_assert_eq!(current.hops.len(), hop + 1);
        }

        // One more relay at the same max_hops cap must refuse with CapReached.
        let mut final_relay_bytes = [0_u8; 32];
        final_relay_bytes[0] = 0xFE;
        final_relay_bytes[31] = 0xA5;
        let final_relay_key = SigningKey::from_bytes(&final_relay_bytes);
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("grp-hops", &origin_hex);
        let mut final_gate = RelayGate::with_max_hops(&final_relay_key, frontier, max_hops);
        prop_assert_eq!(
            final_gate.decide(&current, 9_000),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
    }

    #[test]
    fn relay_ingest_metrics_totals_saturate_without_overflow(
        forwarded in any::<u64>(),
        duplicates in any::<u64>(),
        decode_refused in any::<u64>(),
        boundary_refused in any::<u64>(),
        gate_refused in any::<u64>(),
    ) {
        let metrics = RelayIngestMetrics {
            forwarded,
            duplicates,
            decode_refused,
            boundary_refused,
            gate_refused,
        };
        let refused = metrics.total_refused();
        let received = metrics.total_received();

        prop_assert_eq!(
            refused,
            decode_refused
                .saturating_add(boundary_refused)
                .saturating_add(gate_refused)
        );
        prop_assert_eq!(
            received,
            forwarded
                .saturating_add(duplicates)
                .saturating_add(refused)
        );
        prop_assert!(received >= refused);
    }
}

#[test]
fn admission_and_relay_ingest_domain_constants_are_distinct() {
    assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);
    assert_eq!(SYNC_DOMAIN, "id/sync");
    assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");
    assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
}
