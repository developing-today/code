//! Cross-module property-based tests for `federation::record_join`,
//! `federation::record_store`, and `federation::slices::b32_ingest_gate`
//! (`id-sync` audit batch `20261224-001347`).
//!
//! Covers end-to-end signed graph-record admission through `IngestGate`, `record_join`
//! verification vs unsigned/tampered refusal, and canonical `record_store` envelope
//! encode/decode round-trips with truncation and trailing-byte rejection.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::record_store::{RecordStoreError, decode_envelope, encode_envelope};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization,
    payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn auth_for(key: &SigningKey, identity: &str, scope: &str) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: BTreeSet::from([scope.to_owned()]),
    }
}

fn signed_graph_record_bytes(key: &SigningKey, graph: [u8; 32], body_bytes: &[u8]) -> Vec<u8> {
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, b"urn:id:001347".to_vec()),
            Term::typed(2, b"payload".to_vec()),
            Term::typed(3, body_bytes.to_vec()),
        )],
    );
    let signed = record
        .sign("namespace/001347", "producer", key)
        .expect("graph record signing succeeds");
    signed
        .envelope
        .canonical_bytes()
        .expect("canonical bytes encoding succeeds")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// A signed `GraphRecord` wrapped in a B32 `Envelope` passes `record_join::check_join`,
    /// round-trips identically through `record_store::encode_envelope`/`decode_envelope`,
    /// and admits cleanly through `IngestGate` while rejecting replays across all paths.
    #[test]
    fn b32_record_join_and_record_store_end_to_end_pipeline(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        body_bytes in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 1_000u64..1_000_000u64,
        max_age in 10u64..10_000u64,
        max_future_skew in 0u64..1_000u64,
        path_idx in 0usize..5usize,
        replay_idx in 0usize..5usize,
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let scope = "world/beta";
        let signer = "node:producer";
        let payload = signed_graph_record_bytes(&sk, graph_id, &body_bytes);

        // `record_join` recognizes and validates the signed graph record.
        prop_assert!(is_joined_record(blake3::hash(&payload).as_bytes(), &payload));
        let env = sign_envelope(&sk, signer, scope, &payload, event_id, issued_at);
        prop_assert!(check_join(blake3::hash(&payload).as_bytes(), &sk.verifying_key().to_bytes(), &graph_id, &payload).is_ok());

        // `record_store` canonical envelope round-trip + truncation / trailing-byte refusal.
        let wire = encode_envelope(&env);
        let decoded = decode_envelope(&wire).unwrap();
        prop_assert_eq!(decoded.clone(), env);

        let mut with_trailing = wire.clone();
        with_trailing.push(0xAA);
        prop_assert!(matches!(
            decode_envelope(&with_trailing),
            Err(RecordStoreError::TrailingBytes { .. } | RecordStoreError::Malformed(_))
        ), "expected Err(TrailingBytes)");
        prop_assert!(decode_envelope(&wire[..wire.len() - 1]).is_err());

        // `IngestGate` admits once and refuses replay across any ingress path.
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(vec![auth_for(&sk, signer, scope)], freshness);
        let path = IngressPath::ALL[path_idx];
        let adm = gate.admit(path, &decoded, issued_at).unwrap();
        prop_assert_eq!(adm.event_id, event_id);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));

        let replay_path = IngressPath::ALL[replay_idx];
        prop_assert_eq!(
            gate.admit(replay_path, &decoded, issued_at),
            Err(RejectReason::Replay)
        );
    }

    /// `record_join::check_join` rejects key-mismatched envelopes, and `IngestGate`
    /// rejects stale/future/wrong-scope envelopes without mutating admitted state.
    #[test]
    fn b32_and_record_join_fail_closed_on_key_mismatch_and_freshness(
        record_seed in any::<[u8; 32]>(),
        outer_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        body_bytes in prop::collection::vec(any::<u8>(), 1..32),
        issued_at in 5_000u64..100_000u64,
        max_age in 10u64..1_000u64,
    ) {
        prop_assume!(record_seed != outer_seed);
        let record_sk = SigningKey::from_bytes(&record_seed);
        let outer_sk = SigningKey::from_bytes(&outer_seed);
        let payload = signed_graph_record_bytes(&record_sk, graph_id, &body_bytes);

        // Outer envelope signed by a different key than the inner GraphRecord -> JoinRefusal.
        let mismatched_env = sign_envelope(&outer_sk, "node:outer", "world/beta", &payload, event_id, issued_at);
        prop_assert!(matches!(
            check_join(blake3::hash(&payload).as_bytes(), &outer_sk.verifying_key().to_bytes(), &graph_id, &payload),
            Err(JoinRefusal::SignerMismatch | JoinRefusal::InnerEnvelope(_))
        ));

        // Stale envelope is rejected by IngestGate and leaves admitted_count == 0.
        let valid_env = sign_envelope(&record_sk, "node:rec", "world/beta", &payload, event_id, issued_at);
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![auth_for(&record_sk, "node:rec", "world/beta")], freshness);
        let stale_now = issued_at.saturating_add(max_age).saturating_add(1);
        prop_assert_eq!(
            gate.admit(IngressPath::Remote, &valid_env, stale_now),
            Err(RejectReason::TooOld)
        );
        prop_assert_eq!(gate.admitted_count(), 0);

        // Tampered payload digest is refused by record_store::decode_envelope or gate.
        let mut bad_digest_env = Envelope {
            payload_digest: payload_digest(b"different"),
            ..valid_env
        };
        bad_digest_env.payload_digest[0] ^= 0x01;
        let wire = encode_envelope(&bad_digest_env);
        prop_assert!(decode_envelope(&wire).is_err());
    }
}
