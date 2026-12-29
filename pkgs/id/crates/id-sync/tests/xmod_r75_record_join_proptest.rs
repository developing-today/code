#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::federation::record_join` (Run 75 audit, Refs #4406).

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn triple_strategy() -> impl Strategy<Value = Triple> {
    (
        prop::collection::vec(any::<u8>(), 1..24),
        prop::collection::vec(any::<u8>(), 1..24),
        prop::collection::vec(any::<u8>(), 0..32),
    )
        .prop_map(|(s, p, o)| Triple::new(Term::typed(1, s), Term::typed(2, p), Term::typed(3, o)))
}

proptest! {
    #[test]
    fn valid_signed_graph_record_claims_and_passes_join_admission(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        namespace in "[a-z0-9/_-]{1,20}",
        signer in "[a-z0-9._-]{1,16}",
        triples in prop::collection::vec(triple_strategy(), 0..5),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let verifying_key = key.verifying_key().to_bytes();
        let record = GraphRecord::new(LogicalGraphId::new(graph), triples);
        let signed = record.sign(&namespace, &signer, &key).unwrap();
        let bytes = signed.envelope.canonical_bytes().unwrap();
        let event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &verifying_key, &graph, &bytes), Ok(()));
    }

    #[test]
    fn wrong_event_id_object_id_and_signer_refuse_with_exact_variant(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        namespace in "[a-z0-9/_-]{1,16}",
        signer in "[a-z0-9._-]{1,16}",
        triple in triple_strategy(),
        flip_byte in 0usize..32,
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let verifying_key = key.verifying_key().to_bytes();
        let other_vk = other.verifying_key().to_bytes();

        let record = GraphRecord::new(LogicalGraphId::new(graph), vec![triple]);
        let signed = record.sign(&namespace, &signer, &key).unwrap();
        let bytes = signed.envelope.canonical_bytes().unwrap();
        let event_id = *blake3::hash(&bytes).as_bytes();

        // 1. Wrong event_id still claims the join (envelope decodes) and refuses with EventIdMismatch.
        let mut wrong_event = event_id;
        wrong_event[flip_byte] ^= 0x01;
        prop_assert!(is_joined_record(&wrong_event, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event, &verifying_key, &graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // 2. Wrong object_id refuses with ObjectMismatch.
        let mut wrong_graph = graph;
        wrong_graph[flip_byte] ^= 0x01;
        prop_assert_eq!(
            check_join(&event_id, &verifying_key, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // 3. Wrong verifying_key refuses with SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn tampered_envelope_signature_refuses_as_body_not_valid_record(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        namespace in "[a-z0-9/_-]{1,16}",
        signer in "[a-z0-9._-]{1,16}",
        triple in triple_strategy(),
        sig_bit in 0usize..512,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let verifying_key = key.verifying_key().to_bytes();
        let record = GraphRecord::new(LogicalGraphId::new(graph), vec![triple]);
        let signed = record.sign(&namespace, &signer, &key).unwrap();

        let mut tampered_env = signed.envelope;
        tampered_env.signature[sig_bit / 8] ^= 1u8 << (sig_bit % 8);
        let tampered_bytes = tampered_env.canonical_bytes().unwrap();
        let tampered_event_id = *blake3::hash(&tampered_bytes).as_bytes();

        prop_assert!(is_joined_record(&tampered_event_id, &tampered_bytes));
        prop_assert_eq!(
            check_join(&tampered_event_id, &verifying_key, &graph, &tampered_bytes),
            Err(JoinRefusal::BodyNotValidRecord)
        );
    }

    #[test]
    fn non_envelope_payload_claims_join_only_when_content_addressed(
        body in prop::collection::vec(any::<u8>(), 0..64),
        graph in any::<[u8; 32]>(),
        verifying_key in any::<[u8; 32]>(),
        flip_byte in 0usize..32,
    ) {
        // Prefix with an invalid CBOR break byte 0xFF so RecordEnvelope::decode always fails.
        let mut non_env = Vec::with_capacity(body.len() + 1);
        non_env.push(0xFF);
        non_env.extend_from_slice(&body);

        let digest = *blake3::hash(&non_env).as_bytes();
        prop_assert!(is_joined_record(&digest, &non_env));
        prop_assert_eq!(
            check_join(&digest, &verifying_key, &graph, &non_env),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        let mut other_event = digest;
        other_event[flip_byte] ^= 0x01;
        prop_assert!(!is_joined_record(&other_event, &non_env));
        prop_assert_eq!(
            check_join(&other_event, &verifying_key, &graph, &non_env),
            Err(JoinRefusal::EventIdMismatch)
        );
    }
}
