//! Property-based tests for `id_sync::federation::record_join` (Refs #12279, Refs #12232).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record_bytes(
    key_seed: [u8; 32],
    graph_id: [u8; 32],
    namespace: &str,
    author: &str,
    body_text: &str,
) -> ([u8; 32], [u8; 32], Vec<u8>) {
    let key = SigningKey::from_bytes(&key_seed);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_id),
        vec![Triple::new(
            Term::typed(1, b"urn:note:audit".to_vec()),
            Term::typed(2, b"body".to_vec()),
            Term::typed(3, body_text.as_bytes().to_vec()),
        )],
    );
    let signed = record.sign(namespace, author, &key).unwrap();
    let bytes = signed.envelope.canonical_bytes().unwrap();
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk = key.verifying_key().to_bytes();
    (event_id, vk, bytes)
}

proptest! {
    #[test]
    fn valid_signed_graph_record_passes_is_joined_and_check_join(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        namespace in "[a-z]{2,8}/[a-z]{2,8}",
        author in "[a-z]{2,12}",
        body_text in "[a-zA-Z0-9 _-]{0,48}",
    ) {
        let (event_id, vk, bytes) =
            build_signed_record_bytes(key_seed, graph_id, &namespace, &author, &body_text);

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_id, &bytes), Ok(()));
    }

    #[test]
    fn wrong_event_id_still_claims_join_but_fails_event_id_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=255,
    ) {
        let (mut bad_event, vk, bytes) =
            build_signed_record_bytes(key_seed, graph_id, "ns/notes", "alice", "hello");
        bad_event[flip_idx] ^= flip_mask;

        prop_assert!(is_joined_record(&bad_event, &bytes));
        prop_assert_eq!(
            check_join(&bad_event, &vk, &graph_id, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn wrong_object_id_fails_object_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=255,
    ) {
        let (event_id, vk, bytes) =
            build_signed_record_bytes(key_seed, graph_id, "ns/notes", "alice", "hello");
        let mut bad_graph = graph_id;
        bad_graph[flip_idx] ^= flip_mask;

        prop_assert_eq!(
            check_join(&event_id, &vk, &bad_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }

    #[test]
    fn wrong_verifying_key_fails_signer_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=255,
    ) {
        let (event_id, mut bad_vk, bytes) =
            build_signed_record_bytes(key_seed, graph_id, "ns/notes", "alice", "hello");
        bad_vk[flip_idx] ^= flip_mask;

        prop_assert_eq!(
            check_join(&event_id, &bad_vk, &graph_id, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn non_envelope_body_claims_join_only_when_addressed_by_own_digest(
        payload in proptest::collection::vec(any::<u8>(), 0..64),
        graph_id in any::<[u8; 32]>(),
        vk in any::<[u8; 32]>(),
        flip_idx in 0usize..32,
    ) {
        let mut body = b"not-cbor-envelope:".to_vec();
        body.extend_from_slice(&payload);
        let digest = *blake3::hash(&body).as_bytes();

        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &vk, &graph_id, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        let mut unrelated_event = digest;
        unrelated_event[flip_idx] ^= 0xFF;
        prop_assert!(!is_joined_record(&unrelated_event, &body));
    }
}
