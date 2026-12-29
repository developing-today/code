//! Property-based audit suite for `id-sync::federation::record_join` (#12279, #12232).
//!
//! Covers joined-record recognition (`is_joined_record`), valid signed
//! `GraphRecord` admission (`check_join`), deterministic refusal precedence
//! (`EventIdMismatch` > `ObjectMismatch` > `SignerMismatch`), non-envelope
//! digest claims (`BodyNotEnvelope`), and tampered-envelope rejection
//! (Refs #12279, #12232, #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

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
    subject: &[u8],
    predicate: &[u8],
    object: &[u8],
) -> (Vec<u8>, [u8; 32], [u8; 32]) {
    let key = SigningKey::from_bytes(&key_seed);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_id),
        vec![Triple::new(
            Term::typed(1, subject.to_vec()),
            Term::typed(2, predicate.to_vec()),
            Term::typed(3, object.to_vec()),
        )],
    );
    let signed = record
        .sign(namespace, author, &key)
        .expect("valid GraphRecord signing must succeed");
    let bytes = signed
        .envelope
        .canonical_bytes()
        .expect("signed envelope canonical bytes must succeed");
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk = key.verifying_key().to_bytes();
    (bytes, event_id, vk)
}

proptest! {
    #[test]
    fn prop_valid_signed_record_claims_and_passes_join(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        ns in "[a-z][a-z0-9/_-]{0,15}",
        author in "[a-z][a-z0-9_-]{0,11}",
        body in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let (bytes, event_id, vk) = build_signed_record_bytes(
            key_seed,
            graph_id,
            &ns,
            &author,
            b"urn:node:1",
            b"payload",
            &body,
        );
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_id, &bytes), Ok(()));
    }

    #[test]
    fn prop_wrong_event_id_takes_precedence_and_still_claims_join(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=255,
    ) {
        let (bytes, mut wrong_event, mut wrong_vk) = build_signed_record_bytes(
            key_seed,
            graph_id,
            "namespace/audit",
            "alice",
            b"urn:s",
            b"p",
            b"o",
        );
        wrong_event[flip_idx] ^= flip_mask;
        wrong_vk[0] ^= 0xFF;
        let mut wrong_graph = graph_id;
        wrong_graph[0] ^= 0xFF;

        // Body still decodes as a RecordEnvelope, so it still claims the join.
        prop_assert!(is_joined_record(&wrong_event, &bytes));
        // EventIdMismatch takes precedence over ObjectMismatch and SignerMismatch.
        prop_assert_eq!(
            check_join(&wrong_event, &wrong_vk, &wrong_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn prop_object_mismatch_precedes_signer_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=255,
    ) {
        let (bytes, event_id, vk) = build_signed_record_bytes(
            key_seed,
            graph_id,
            "namespace/audit",
            "bob",
            b"urn:s",
            b"p",
            b"o",
        );
        let mut wrong_graph = graph_id;
        wrong_graph[flip_idx] ^= flip_mask;
        let mut wrong_vk = vk;
        wrong_vk[flip_idx] ^= flip_mask;

        prop_assert_eq!(
            check_join(&event_id, &vk, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &graph_id, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
        // When both object and signer mismatch, ObjectMismatch wins.
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }

    #[test]
    fn prop_non_envelope_body_digest_claim_refuses_body_not_envelope(
        raw in prop::collection::vec(any::<u8>(), 0..96),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=255,
    ) {
        let mut body = b"not-a-cbor-envelope:".to_vec();
        body.extend_from_slice(&raw);
        let digest = *blake3::hash(&body).as_bytes();
        let mut unrelated = digest;
        unrelated[flip_idx] ^= flip_mask;

        prop_assert!(is_joined_record(&digest, &body));
        prop_assert!(!is_joined_record(&unrelated, &body));
        prop_assert_eq!(
            check_join(&digest, &[0_u8; 32], &[0_u8; 32], &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );
    }

    #[test]
    fn prop_mutated_signed_envelope_never_passes_even_with_recomputed_digest(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_mask in 1_u8..=255,
    ) {
        let (mut bytes, _orig_event, vk) = build_signed_record_bytes(
            key_seed,
            graph_id,
            "namespace/audit",
            "carol",
            b"urn:s",
            b"p",
            b"v",
        );
        let last = bytes.len() - 1;
        bytes[last] ^= flip_mask;
        let recomputed = *blake3::hash(&bytes).as_bytes();

        let outcome = check_join(&recomputed, &vk, &graph_id, &bytes);
        prop_assert!(
            matches!(
                outcome,
                Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
            ),
            "tampered envelope must be refused, got {outcome:?}"
        );
    }
}
