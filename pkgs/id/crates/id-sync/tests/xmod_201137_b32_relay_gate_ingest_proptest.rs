//! Cross-module property-based tests for `b32_ingest_gate`, `relay_gate`, and
//! `relay_ingest`.
//!
//! Producer batch `20261222-201137` (Rank 3).

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use id_sync::relay_ingest::{CHAINED_RELAY_ALPN, RelayIngestMetrics};

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #[test]
    fn b32_ingest_gate_uniform_across_paths_freshness_and_replay(
        seed in key_strategy(),
        event_id in key_strategy(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 1_000u64..100_000,
        max_age in 10u64..500,
        max_future_skew in 10u64..500,
        path_idx in 0usize..5,
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let pubkey = signing.verifying_key().to_bytes();
        let auth = SignerAuthorization {
            identity: "node.example".to_owned(),
            verifying_key: pubkey,
            scopes: BTreeSet::from(["scope.allowed".to_owned()]),
        };
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let path = IngressPath::ALL[path_idx];

        let env = sign_envelope(&signing, "node.example", "scope.allowed", &payload, event_id, issued_at);

        // Unsigned envelope is always refused regardless of path.
        let mut gate = IngestGate::new(vec![auth.clone()], freshness);
        let mut unsigned = env.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, issued_at), Err(RejectReason::Unsigned));
        prop_assert_eq!(gate.admitted_count(), 0);

        // Unauthorized scope is refused.
        let wrong_scope = sign_envelope(&signing, "node.example", "scope.denied", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &wrong_scope, issued_at),
            Err(RejectReason::NotAuthorized { scope: "scope.denied".to_owned() })
        );

        // Stale and future-skewed timestamps are refused without mutating admitted state.
        prop_assert_eq!(
            gate.admit(path, &env, issued_at.saturating_add(max_age).saturating_add(1)),
            Err(RejectReason::Stale)
        );
        prop_assert_eq!(
            gate.admit(path, &env, issued_at.saturating_sub(max_future_skew.saturating_add(1))),
            Err(RejectReason::FutureSkew)
        );
        prop_assert_eq!(gate.admitted_count(), 0);

        // Valid envelope is admitted once and replayed delivery is refused on any path.
        let admission = gate.admit(path, &env, issued_at).expect("valid admission");
        prop_assert_eq!(admission.path, path);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_count(), 1);

        let next_path = IngressPath::ALL[(path_idx + 1) % IngressPath::ALL.len()];
        prop_assert_eq!(gate.admit(next_path, &env, issued_at), Err(RejectReason::Replay));
    }

    #[test]
    fn relay_gate_authorization_dedupe_and_hop_cap(
        origin_seed in key_strategy(),
        relay_seed in key_strategy(),
        group in "[a-z][a-z0-9-]{2,16}",
        seq in 1u64..10_000,
        bytes in prop::collection::vec(any::<u8>(), 1..64),
        at in 1u64..1_000_000,
    ) {
        prop_assume!(origin_seed != relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes },
            at,
        )
        .expect("signed chained envelope");
        let orig_id = env.message_id().expect("message id");
        let msg = RelayedMessage::new(env.clone());

        // Empty allowlist refuses origin with NotAuthorized.
        let mut closed_gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        prop_assert_eq!(
            closed_gate.decide(&msg, at + 1),
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: env.origin.clone(),
                group: group.clone(),
            })
        );
        prop_assert_eq!(closed_gate.forwarded(), 0);

        // Authorized origin is forwarded once with unchanged message_id, then deduped.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &env.origin);
        let mut gate = RelayGate::new(&relay_key, frontier.clone());
        match gate.decide(&msg, at + 1) {
            GateDecision::Forward(fwd) => {
                prop_assert_eq!(fwd.hops.len(), 1);
                prop_assert_eq!(fwd.envelope.message_id().expect("fwd id"), orig_id);
            }
            GateDecision::Refuse(r) => prop_assert!(false, "unexpected refusal: {r}"),
        }
        prop_assert_eq!(gate.forwarded(), 1);
        prop_assert_eq!(gate.dedupe_len(), 1);
        prop_assert_eq!(
            gate.decide(&msg, at + 2),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );

        // Cap of 0 refuses forwarding with CapReached.
        let mut zero_cap = RelayGate::with_max_hops(&relay_key, frontier, 0);
        prop_assert_eq!(
            zero_cap.decide(&msg, at + 1),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
    }

    #[test]
    fn relay_ingest_metrics_saturating_totals(
        forwarded in any::<u64>(),
        duplicates in any::<u64>(),
        decode_refused in any::<u64>(),
        boundary_refused in any::<u64>(),
        gate_refused in any::<u64>(),
    ) {
        prop_assert_eq!(CHAINED_RELAY_ALPN, b"/id-chained-relay/1");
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
    }
}
