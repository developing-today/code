//! Property-based tests for `id_sync::federation::record_join`.
//!
//! Covers valid joined-record admission, BLAKE3 event-id claim detection,
//! non-envelope body refusal (`BodyNotEnvelope`), wrong event-id refusal
//! (`EventIdMismatch`), wrong logical graph refusal (`ObjectMismatch`),
//! wrong verifying key refusal (`SignerMismatch`), and refusal precedence.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record_bytes(
    key_bytes: [u8; 32],
    graph: [u8; 32],
    namespace: &str,
    author: &str,
    subject: &[u8],
    predicate: &[u8],
    object: &[u8],
) -> Result<(Vec<u8>, [u8; 32], [u8; 32]), TestCaseError> {
    let key = SigningKey::from_bytes(&key_bytes);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, subject.to_vec()),
            Term::typed(2, predicate.to_vec()),
            Term::typed(3, object.to_vec()),
        )],
    );
    let signed = record
        .sign(namespace, author, &key)
        .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
    let bytes = signed
        .envelope
        .canonical_bytes()
        .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err}")))?;
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk = key.verifying_key().to_bytes();
    Ok((bytes, event_id, vk))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn valid_signed_record_claims_join_and_passes_check_join(
        key_bytes in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        ns in "[a-z][a-z0-9/]{2,16}",
        author in "[a-z][a-z0-9_-]{1,12}",
        subj in prop::collection::vec(any::<u8>(), 1..=24),
        pred in prop::collection::vec(any::<u8>(), 1..=24),
        obj in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_bytes, graph, &ns, &author, &subj, &pred, &obj)?;

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph, &bytes), Ok(()));
    }

    #[test]
    fn wrong_event_id_still_claims_join_and_fails_with_event_id_mismatch(
        key_bytes in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let (bytes, event_id, vk) = build_signed_record_bytes(
            key_bytes,
            graph,
            "namespace/notes",
            "alice",
            b"urn:note:1",
            b"body",
            b"payload",
        )?;

        let mut bad_event_id = event_id;
        bad_event_id[flip_idx] ^= flip_mask;
        prop_assert_ne!(bad_event_id, event_id);

        // Body still decodes as a RecordEnvelope, so it still claims the join.
        prop_assert!(is_joined_record(&bad_event_id, &bytes));
        // EventIdMismatch takes precedence even if object_id and vk are also wrong.
        let wrong_graph = [graph[0].wrapping_add(1); 32];
        let wrong_vk = [vk[0].wrapping_add(1); 32];
        prop_assert_eq!(
            check_join(&bad_event_id, &wrong_vk, &wrong_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn wrong_object_id_fails_with_object_mismatch(
        key_bytes in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let (bytes, event_id, vk) = build_signed_record_bytes(
            key_bytes,
            graph,
            "namespace/notes",
            "alice",
            b"urn:note:2",
            b"body",
            b"hello",
        )?;

        let mut bad_graph = graph;
        bad_graph[flip_idx] ^= flip_mask;
        prop_assert_ne!(bad_graph, graph);

        prop_assert_eq!(
            check_join(&event_id, &vk, &bad_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }

    #[test]
    fn wrong_verifying_key_fails_with_signer_mismatch(
        key_bytes in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let (bytes, event_id, vk) = build_signed_record_bytes(
            key_bytes,
            graph,
            "namespace/notes",
            "alice",
            b"urn:note:3",
            b"body",
            b"world",
        )?;

        let mut bad_vk = vk;
        bad_vk[flip_idx] ^= flip_mask;
        prop_assert_ne!(bad_vk, vk);

        prop_assert_eq!(
            check_join(&event_id, &bad_vk, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn non_envelope_body_addressed_by_own_digest_refuses_body_not_envelope(
        body in prop::collection::vec(any::<u8>(), 0..=40),
        vk in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));

        let mut other_id = digest;
        other_id[0] ^= 0xFF;

        // Short arbitrary payloads are not valid signed envelopes.
        if !is_joined_record(&other_id, &body) {
            prop_assert_eq!(
                check_join(&digest, &vk, &graph, &body),
                Err(JoinRefusal::BodyNotEnvelope)
            );
        }
    }
}
