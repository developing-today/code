//! Property-based tests for `relay_gate` and `relay_ingest` (Run 31).

#![expect(clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayRefusal, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};
use proptest::prelude::*;

fn hex_of(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

proptest! {
    #[test]
    fn relay_gate_authorizes_forwards_dedupes_and_blocks_unauthorized(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in "[a-z0-9-]{3,20}",
        seq in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..32),
        at in 1u64..100_000
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_id = hex_of(&origin_key.verifying_key().to_bytes());

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "chat.msg",
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .expect("sign chained envelope");
        let msg = RelayedMessage::new(env);

        // Empty allowlist must refuse with NotAuthorized.
        let mut unauth_gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        prop_assert_eq!(
            unauth_gate.decide(&msg, at + 1),
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: origin_id.clone(),
                group: group.clone(),
            })
        );
        prop_assert_eq!(unauth_gate.forwarded(), 0);

        // Authorized origin is forwarded once with relay hop appended, then suppressed as Duplicate.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_id);
        let mut gate = RelayGate::new(&relay_key, frontier);

        let first = gate.decide(&msg, at + 1);
        match first {
            GateDecision::Forward(forwarded) => {
                prop_assert_eq!(forwarded.hops.len(), 1);
                prop_assert_eq!(&forwarded.hops[0].relay, &gate.relay_id());
                prop_assert!(forwarded.check_hops().is_ok());

                // Re-feeding the forwarded message (already carrying this relay's hop) is refused.
                let loop_decision = gate.decide(&forwarded, at + 2);
                prop_assert!(matches!(
                    loop_decision,
                    GateDecision::Refuse(GateRefusal::AlreadyInChain | GateRefusal::Duplicate)
                ));
            }
            GateDecision::Refuse(reason) => {
                prop_assert!(false, "expected Forward, got Refuse({reason:?})");
            }
        }
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(
            gate.decide(&msg, at + 3),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );

        // GateRefusal conversion from RelayRefusal preserves variant semantics.
        prop_assert_eq!(GateRefusal::from(RelayRefusal::AlreadyInChain), GateRefusal::AlreadyInChain);
        prop_assert_eq!(GateRefusal::from(RelayRefusal::CapReached), GateRefusal::CapReached);
    }

    #[test]
    fn relay_ingest_metrics_saturating_totals_never_overflow(
        forwarded in any::<u64>(),
        duplicates in any::<u64>(),
        decode_refused in any::<u64>(),
        boundary_refused in any::<u64>(),
        gate_refused in any::<u64>()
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
        prop_assert!(m.total_received() >= m.total_refused());
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
    }
}
