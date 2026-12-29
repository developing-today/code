#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::record_join`
//! (Run 72 audit, Refs #4406, Refs #20785).

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::{Envelope as RecordEnvelope, LogicalGraphId};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record_bytes(
    key_seed: [u8; 32],
    graph_id: [u8; 32],
    subj: &[u8],
    pred: &[u8],
    obj: &[u8],
) -> (Vec<u8>, [u8; 32], [u8; 32]) {
    let key = SigningKey::from_bytes(&key_seed);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_id),
        vec![Triple::new(
            Term::typed(1, subj.to_vec()),
            Term::typed(2, pred.to_vec()),
            Term::typed(3, obj.to_vec()),
        )],
    );
    let signed = record
        .sign("namespace/audit", "proptest", &key)
        .expect("signing valid graph record succeeds");
    let bytes = signed
        .envelope
        .canonical_bytes()
        .expect("canonical bytes succeed");
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk = key.verifying_key().to_bytes();
    (bytes, event_id, vk)
}

proptest! {
    #[test]
    fn valid_signed_graph_record_passes_join_admission(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        subj in prop::collection::vec(any::<u8>(), 1..=32),
        pred in prop::collection::vec(any::<u8>(), 1..=32),
        obj in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let (bytes, event_id, vk) = build_signed_record_bytes(key_seed, graph_id, &subj, &pred, &obj);
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_id, &bytes), Ok(()));
    }

    #[test]
    fn wrong_event_id_refused_with_event_id_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        xor_byte in 1u8..=255,
    ) {
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_seed, graph_id, b"urn:s", b"p", b"o");
        let mut bad_event_id = event_id;
        bad_event_id[0] ^= xor_byte;

        // Still claims the join because the body decodes as a RecordEnvelope.
        prop_assert!(is_joined_record(&bad_event_id, &bytes));
        prop_assert_eq!(
            check_join(&bad_event_id, &vk, &graph_id, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn wrong_object_id_refused_with_object_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        xor_byte in 1u8..=255,
    ) {
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_seed, graph_id, b"urn:s", b"p", b"o");
        let mut bad_graph = graph_id;
        bad_graph[0] ^= xor_byte;

        prop_assert_eq!(
            check_join(&event_id, &vk, &bad_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }

    #[test]
    fn wrong_verifying_key_refused_with_signer_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        xor_byte in 1u8..=255,
    ) {
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_seed, graph_id, b"urn:s", b"p", b"o");
        let mut bad_vk = vk;
        bad_vk[0] ^= xor_byte;

        prop_assert_eq!(
            check_join(&event_id, &bad_vk, &graph_id, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn non_envelope_payload_behavior_matches_content_address_claim(
        body in prop::collection::vec(any::<u8>(), 0..=128),
        xor_byte in 1u8..=255,
    ) {
        prop_assume!(RecordEnvelope::decode(&body).is_err());
        let digest = *blake3::hash(&body).as_bytes();

        // Addressed by its own digest -> claims join, fails decode as BodyNotEnvelope.
        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &[0u8; 32], &[0u8; 32], &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        // Unrelated event id -> does not claim join.
        let mut other_id = digest;
        other_id[0] ^= xor_byte;
        prop_assert!(!is_joined_record(&other_id, &body));
    }
}
