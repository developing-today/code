//! Property-based tests for `federation::slices::b32_ingest_gate` and
//! `federation::record_join` (Run 32, Rank 1 `24f30aff5714d9ce`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

fn auth_for(key: &SigningKey, identity: &str, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

fn signed_graph_record_bytes(key: &SigningKey, graph: [u8; 32], body_bytes: &[u8]) -> Vec<u8> {
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, b"urn:id:r32".to_vec()),
            Term::typed(2, b"payload".to_vec()),
            Term::typed(3, body_bytes.to_vec()),
        )],
    );
    let signed = record
        .sign("namespace/r32", "producer", key)
        .expect("graph record signing succeeds");
    signed
        .envelope
        .canonical_bytes()
        .expect("canonical bytes encoding succeeds")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b32_all_ingress_paths_enforce_identical_admission_and_replay_rules(
        key_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 1_000u64..1_000_000u64,
        max_age in 0u64..10_000u64,
        max_future_skew in 0u64..10_000u64,
        path_idx in 0usize..5usize,
        replay_path_idx in 0usize..5usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let scope = "world/alpha";
        let signer = "alice";
        let env = sign_envelope(&key, signer, scope, &payload, event_id, issued_at);
        let freshness = FreshnessWindow { max_age, max_future_skew };
        let mut gate = IngestGate::new(vec![auth_for(&key, signer, &[scope])], freshness);

        let path = IngressPath::ALL[path_idx];
        let admission = gate.admit(path, &env, issued_at).expect("fresh valid envelope admits");
        prop_assert_eq!(admission.signer, signer);
        prop_assert_eq!(admission.scope, scope);
        prop_assert_eq!(admission.event_id, event_id);
        prop_assert_eq!(admission.path, path);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));

        // Replaying the same event_id on any ingress path is refused as Replay.
        let replay_path = IngressPath::ALL[replay_path_idx];
        prop_assert_eq!(gate.admit(replay_path, &env, issued_at), Err(RejectReason::Replay));
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn b32_unsigned_and_unknown_signer_refusals_leave_state_unchanged(
        key_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
        now in 100u64..100_000u64,
        path_idx in 0usize..5usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut env = sign_envelope(&key, "alice", "world/a", &payload, event_id, now);
        let freshness = FreshnessWindow { max_age: 60, max_future_skew: 60 };
        let path = IngressPath::ALL[path_idx];

        // Empty signer table fails closed with UnknownSigner.
        let mut empty_gate = IngestGate::new(Vec::new(), freshness);
        prop_assert_eq!(empty_gate.admit(path, &env, now), Err(RejectReason::UnknownSigner));
        prop_assert_eq!(empty_gate.admitted_count(), 0);

        // Unsigned takes precedence even over UnknownSigner.
        env.signature = None;
        prop_assert_eq!(empty_gate.admit(path, &env, now), Err(RejectReason::Unsigned));
        prop_assert_eq!(empty_gate.admitted_count(), 0);
    }

    #[test]
    fn b32_tampered_fields_or_wrong_scope_or_mismatch_are_refused(
        key_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        now in 1_000u64..100_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let freshness = FreshnessWindow { max_age: 600, max_future_skew: 60 };
        let mut gate = IngestGate::new(vec![auth_for(&key, "alice", &["world/ok"])], freshness);

        // 1. SignerMismatch takes precedence over signature check.
        let wrong_id = sign_envelope(&key, "mallory", "world/ok", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Local, &wrong_id, now),
            Err(RejectReason::SignerMismatch {
                claimed: "mallory".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );

        // 2. Signature invalid when payload_digest is altered post-signing.
        let mut bad_sig = sign_envelope(&key, "alice", "world/ok", &payload, event_id, now);
        bad_sig.payload_digest[0] ^= 0xff;
        prop_assert_eq!(
            gate.admit(IngressPath::Remote, &bad_sig, now),
            Err(RejectReason::InvalidSignature)
        );

        // 3. SemanticInvalid when payload bytes are mutated without changing signed digest.
        let mut bad_payload = sign_envelope(&key, "alice", "world/ok", &payload, event_id, now);
        bad_payload.payload[0] ^= 0x01;
        prop_assert_eq!(
            gate.admit(IngressPath::Hosted, &bad_payload, now),
            Err(RejectReason::SemanticInvalid)
        );

        // 4. NotAuthorized when signed for an unauthorized scope.
        let wrong_scope = sign_envelope(&key, "alice", "world/denied", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Internal, &wrong_scope, now),
            Err(RejectReason::NotAuthorized { scope: "world/denied".to_owned() })
        );
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn b32_freshness_window_boundaries_and_u64_max_saturation(
        key_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..24),
        issued_at in 10_000u64..100_000u64,
        max_age in 1u64..5_000u64,
        max_future_skew in 1u64..5_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let env = sign_envelope(&key, "alice", "scope", &payload, event_id, issued_at);
        let freshness = FreshnessWindow { max_age, max_future_skew };

        // Exactly at max_age boundary admits; 1 second past is Stale.
        let mut g_stale = IngestGate::new(vec![auth_for(&key, "alice", &["scope"])], freshness);
        prop_assert_eq!(
            g_stale.admit(IngressPath::Loopback, &env, issued_at + max_age + 1),
            Err(RejectReason::Stale)
        );
        prop_assert!(g_stale.admit(IngressPath::Loopback, &env, issued_at + max_age).is_ok());

        // Exactly at max_future_skew boundary admits; 1 second earlier is FutureSkew.
        let mut g_future = IngestGate::new(vec![auth_for(&key, "alice", &["scope"])], freshness);
        let too_early = issued_at - max_future_skew - 1;
        prop_assert_eq!(
            g_future.admit(IngressPath::Local, &env, too_early),
            Err(RejectReason::FutureSkew)
        );
        prop_assert!(g_future.admit(IngressPath::Local, &env, issued_at - max_future_skew).is_ok());

        // Near u64::MAX saturating_add must never panic or overflow.
        let env_max = sign_envelope(&key, "alice", "scope", &payload, event_id, u64::MAX);
        let mut g_max = IngestGate::new(vec![auth_for(&key, "alice", &["scope"])], freshness);
        prop_assert!(g_max.admit(IngressPath::Remote, &env_max, u64::MAX).is_ok());
        prop_assert_eq!(payload_digest(&payload), env.payload_digest);
    }

    #[test]
    fn record_join_accepts_valid_joined_records_and_refuses_every_mismatch(
        key_seed in any::<[u8; 32]>(),
        other_key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        body_bytes in prop::collection::vec(any::<u8>(), 0..48),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let vk = key.verifying_key().to_bytes();
        let bytes = signed_graph_record_bytes(&key, graph, &body_bytes);
        let event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph, &bytes), Ok(()));

        // Wrong event_id -> EventIdMismatch.
        let mut wrong_event = event_id;
        wrong_event[0] ^= 0x01;
        prop_assert!(is_joined_record(&wrong_event, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event, &vk, &graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Wrong object_id -> ObjectMismatch.
        let mut wrong_graph = graph;
        wrong_graph[0] ^= 0x01;
        prop_assert_eq!(
            check_join(&event_id, &vk, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // Wrong verifying_key -> SignerMismatch.
        let other_vk = SigningKey::from_bytes(&other_key_seed).verifying_key().to_bytes();
        if other_vk != vk {
            prop_assert_eq!(
                check_join(&event_id, &other_vk, &graph, &bytes),
                Err(JoinRefusal::SignerMismatch)
            );
        }
    }

    #[test]
    fn record_join_non_envelope_body_digest_claims_join_and_refuses_as_body_not_envelope(
        raw in prop::collection::vec(any::<u8>(), 0..64),
        vk in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
    ) {
        let event_id = *blake3::hash(&raw).as_bytes();
        prop_assert!(is_joined_record(&event_id, &raw));
        // Random short bytes are not valid canonical CBOR signed envelopes.
        let res = check_join(&event_id, &vk, &graph, &raw);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));
    }
}
