//! Property-based tests for `id_sync::federation::record_join`
//! (Run 128 audit, Refs #12279, #12232, #4406).

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record_bytes(
    key: &SigningKey,
    graph: [u8; 32],
    payload: Vec<u8>,
) -> Result<Vec<u8>, TestCaseError> {
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, b"urn:note:r128".to_vec()),
            Term::typed(2, b"body".to_vec()),
            Term::typed(3, payload),
        )],
    );
    let Ok(signed) = record.sign("namespace/notes", "alice", key) else {
        return Err(TestCaseError::fail("graph record must sign"));
    };
    let Ok(bytes) = signed.envelope.canonical_bytes() else {
        return Err(TestCaseError::fail("signed envelope must serialize"));
    };
    Ok(bytes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_signed_graph_record_passes_check_join_and_claims_join(
        key_seed in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..32),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let bytes = build_signed_record_bytes(&key, graph_bytes, payload)?;
        let event_id = *blake3::hash(&bytes).as_bytes();
        let vk = key.verifying_key().to_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_bytes, &bytes), Ok(()));
    }

    #[test]
    fn tampered_event_id_object_id_and_signer_refused_with_exact_precedence(
        key_seed in any::<[u8; 32]>(),
        other_key_seed in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        flip_idx in 0usize..32usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let other_key = SigningKey::from_bytes(&other_key_seed);
        let bytes = build_signed_record_bytes(&key, graph_bytes, b"hello-r128".to_vec())?;
        let event_id = *blake3::hash(&bytes).as_bytes();
        let vk = key.verifying_key().to_bytes();
        let other_vk = other_key.verifying_key().to_bytes();

        let mut bad_event_id = event_id;
        if let Some(byte) = bad_event_id.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        let mut bad_graph = graph_bytes;
        if let Some(byte) = bad_graph.get_mut(flip_idx) {
            *byte ^= 0x01;
        }

        prop_assert!(is_joined_record(&bad_event_id, &bytes));
        prop_assert_eq!(
            check_join(&bad_event_id, &vk, &bad_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &bad_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
        if other_vk != vk {
            prop_assert_eq!(
                check_join(&event_id, &other_vk, &graph_bytes, &bytes),
                Err(JoinRefusal::SignerMismatch)
            );
        }
    }

    #[test]
    fn non_envelope_body_digest_claim_and_rejection_invariants(
        suffix in proptest::collection::vec(any::<u8>(), 0..64),
        vk in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        flip_idx in 0usize..32usize,
    ) {
        let mut raw = b"not-a-cbor-envelope:".to_vec();
        raw.extend_from_slice(&suffix);
        let digest = *blake3::hash(&raw).as_bytes();

        prop_assert!(is_joined_record(&digest, &raw));
        prop_assert_eq!(
            check_join(&digest, &vk, &graph, &raw),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        let mut wrong_id = digest;
        if let Some(byte) = wrong_id.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        prop_assert!(!is_joined_record(&wrong_id, &raw));
        prop_assert_eq!(
            check_join(&wrong_id, &vk, &graph, &raw),
            Err(JoinRefusal::EventIdMismatch)
        );
    }
}
