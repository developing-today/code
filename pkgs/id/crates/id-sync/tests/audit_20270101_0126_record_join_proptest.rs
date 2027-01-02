#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for [`id_sync::federation::record_join`].

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record(
    secret_key: [u8; 32],
    graph_id: [u8; 32],
    subject: Vec<u8>,
    predicate: Vec<u8>,
    object: Vec<u8>,
) -> ([u8; 32], [u8; 32], Vec<u8>) {
    let key = SigningKey::from_bytes(&secret_key);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_id),
        vec![Triple::new(
            Term::typed(1, subject),
            Term::typed(2, predicate),
            Term::typed(3, object),
        )],
    );
    let signed = record
        .sign("namespace/notes", "alice", &key)
        .expect("signing works");
    let bytes = signed
        .envelope
        .canonical_bytes()
        .expect("canonical bytes work");
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk = key.verifying_key().to_bytes();
    (event_id, vk, bytes)
}

proptest! {
    #[test]
    fn valid_signed_record_passes_join_and_is_joined(
        secret_key in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        subject in prop::collection::vec(any::<u8>(), 1..=32),
        predicate in prop::collection::vec(any::<u8>(), 1..=32),
        object in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let (event_id, vk, bytes) =
            build_signed_record(secret_key, graph_id, subject, predicate, object);
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_id, &bytes), Ok(()));
    }

    #[test]
    fn mismatched_event_id_returns_event_id_mismatch(
        secret_key in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let (event_id, vk, bytes) = build_signed_record(
            secret_key,
            graph_id,
            b"urn:note:1".to_vec(),
            b"body".to_vec(),
            b"hello".to_vec(),
        );
        let mut wrong_event_id = event_id;
        wrong_event_id[flip_idx] ^= flip_mask;
        // Valid RecordEnvelope still claims the join via decode check.
        prop_assert!(is_joined_record(&wrong_event_id, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event_id, &vk, &graph_id, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn mismatched_object_id_returns_object_mismatch(
        secret_key in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let (event_id, vk, bytes) = build_signed_record(
            secret_key,
            graph_id,
            b"urn:note:2".to_vec(),
            b"title".to_vec(),
            b"audit".to_vec(),
        );
        let mut wrong_graph_id = graph_id;
        wrong_graph_id[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            check_join(&event_id, &vk, &wrong_graph_id, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }

    #[test]
    fn mismatched_verifying_key_returns_signer_mismatch(
        secret_key in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let (event_id, vk, bytes) = build_signed_record(
            secret_key,
            graph_id,
            b"urn:note:3".to_vec(),
            b"tag".to_vec(),
            b"sync".to_vec(),
        );
        let mut wrong_vk = vk;
        wrong_vk[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &graph_id, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn self_hashed_raw_body_is_refused(
        body in prop::collection::vec(any::<u8>(), 0..=128),
        vk in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
    ) {
        let event_id = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&event_id, &body));
        let res = check_join(&event_id, &vk, &graph_id, &body);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));
    }

    #[test]
    fn tampered_signed_body_rehashed_is_rejected(
        secret_key in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        byte_pos_seed in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let (_event_id, vk, mut bytes) = build_signed_record(
            secret_key,
            graph_id,
            b"urn:note:4".to_vec(),
            b"body".to_vec(),
            b"integrity".to_vec(),
        );
        let idx = byte_pos_seed % bytes.len();
        bytes[idx] ^= flip_mask;
        let tampered_event_id = *blake3::hash(&bytes).as_bytes();
        prop_assert!(check_join(&tampered_event_id, &vk, &graph_id, &bytes).is_err());
    }
}

#[test]
fn join_refusal_precedence_and_empty_body_boundary() {
    let graph_id = [0x22; 32];
    let (event_id, vk, bytes) = build_signed_record(
        [0x09; 32],
        graph_id,
        b"urn:note:boundary".to_vec(),
        b"k".to_vec(),
        b"v".to_vec(),
    );

    let mut wrong_event = event_id;
    wrong_event[0] ^= 0xFF;
    let mut wrong_graph = graph_id;
    wrong_graph[0] ^= 0xFF;
    let mut wrong_vk = vk;
    wrong_vk[0] ^= 0xFF;

    // EventIdMismatch takes precedence over ObjectMismatch and SignerMismatch.
    assert_eq!(
        check_join(&wrong_event, &wrong_vk, &wrong_graph, &bytes),
        Err(JoinRefusal::EventIdMismatch)
    );
    // ObjectMismatch takes precedence over SignerMismatch.
    assert_eq!(
        check_join(&event_id, &wrong_vk, &wrong_graph, &bytes),
        Err(JoinRefusal::ObjectMismatch)
    );
    // Empty body addressed by its own digest fails decode cleanly.
    let empty_hash = *blake3::hash(b"").as_bytes();
    assert!(is_joined_record(&empty_hash, b""));
    assert_eq!(
        check_join(&empty_hash, &vk, &graph_id, b""),
        Err(JoinRefusal::BodyNotEnvelope)
    );
    assert!(!format!("{:?}", JoinRefusal::SignerMismatch).is_empty());
}
