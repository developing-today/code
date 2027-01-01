//! Property-based tests for `id_sync::federation::record_join`
//! (`is_joined_record`, `check_join`, and `JoinRefusal` precedence).
//!
//! Producer batch `id-sync-xmod-222639-record-join-proptest-v1` (Refs #12279).

#![forbid(unsafe_code)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9/_-]{1,18}"
}

fn triple_strategy() -> impl Strategy<Value = (Vec<u8>, Vec<u8>, Vec<u8>)> {
    (
        prop::collection::vec(any::<u8>(), 1..=24),
        prop::collection::vec(any::<u8>(), 1..=24),
        prop::collection::vec(any::<u8>(), 1..=24),
    )
}

fn build_signed_record_bytes(
    key: &SigningKey,
    graph: [u8; 32],
    namespace: &str,
    author: &str,
    triples: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)>,
) -> Result<Vec<u8>, String> {
    let converted = triples
        .into_iter()
        .map(|(s, p, o)| Triple::new(Term::typed(1, s), Term::typed(2, p), Term::typed(3, o)))
        .collect();
    let record = GraphRecord::new(LogicalGraphId::new(graph), converted);
    let signed = record
        .sign(namespace, author, key)
        .map_err(|err| format!("record sign failed: {err:?}"))?;
    signed
        .envelope
        .canonical_bytes()
        .map_err(|err| format!("canonical_bytes failed: {err:?}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_valid_multi_triple_record_passes_join_and_is_idempotent(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        namespace in ident_strategy(),
        author in ident_strategy(),
        triples in prop::collection::vec(triple_strategy(), 0..=4),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let bytes = build_signed_record_bytes(&key, graph, &namespace, &author, triples)
            .map_err(TestCaseError::fail)?;
        let event_id = *blake3::hash(&bytes).as_bytes();
        let verifying_key = key.verifying_key().to_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &verifying_key, &graph, &bytes), Ok(()));
        prop_assert_eq!(check_join(&event_id, &verifying_key, &graph, &bytes), Ok(()));
    }

    #[test]
    fn prop_event_id_mismatch_precedes_object_signer_and_body_checks(
        key_seed in any::<[u8; 32]>(),
        wrong_key in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        wrong_graph in any::<[u8; 32]>(),
        wrong_event_id in any::<[u8; 32]>(),
        triple in triple_strategy(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let bytes = build_signed_record_bytes(&key, graph, "ns/join", "alice", vec![triple])
            .map_err(TestCaseError::fail)?;
        let true_event_id = *blake3::hash(&bytes).as_bytes();
        prop_assume!(wrong_event_id != true_event_id);

        prop_assert!(is_joined_record(&wrong_event_id, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event_id, &wrong_key, &wrong_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn prop_object_mismatch_precedes_signer_mismatch(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        wrong_graph in any::<[u8; 32]>(),
        triple in triple_strategy(),
    ) {
        prop_assume!(graph != wrong_graph);
        let key = SigningKey::from_bytes(&key_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let verifying_key = key.verifying_key().to_bytes();
        let wrong_verifying_key = other_key.verifying_key().to_bytes();
        prop_assume!(verifying_key != wrong_verifying_key);

        let bytes = build_signed_record_bytes(&key, graph, "ns/join", "bob", vec![triple])
            .map_err(TestCaseError::fail)?;
        let event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert_eq!(
            check_join(&event_id, &wrong_verifying_key, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
        prop_assert_eq!(
            check_join(&event_id, &wrong_verifying_key, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn prop_tampered_canonical_bytes_rejected_even_with_recomputed_digest(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        triple in triple_strategy(),
        flip_pos in any::<usize>(),
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let verifying_key = key.verifying_key().to_bytes();
        let mut bytes = build_signed_record_bytes(&key, graph, "ns/join", "carol", vec![triple])
            .map_err(TestCaseError::fail)?;
        prop_assume!(!bytes.is_empty());

        let idx = flip_pos % bytes.len();
        bytes[idx] ^= flip_mask;
        let recomputed_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&recomputed_id, &bytes));
        let outcome = check_join(&recomputed_id, &verifying_key, &graph, &bytes);
        prop_assert!(
            matches!(
                outcome,
                Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
            ),
            "tampered bytes must be refused, got {outcome:?}"
        );
    }

    #[test]
    fn prop_truncated_envelope_prefix_with_recomputed_digest_is_refused(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        triple in triple_strategy(),
        cut_seed in any::<usize>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let verifying_key = key.verifying_key().to_bytes();
        let bytes = build_signed_record_bytes(&key, graph, "ns/join", "dave", vec![triple])
            .map_err(TestCaseError::fail)?;
        prop_assume!(!bytes.is_empty());

        let prefix_len = cut_seed % bytes.len();
        let truncated = &bytes[..prefix_len];
        let recomputed_id = *blake3::hash(truncated).as_bytes();

        prop_assert!(is_joined_record(&recomputed_id, truncated));
        let outcome = check_join(&recomputed_id, &verifying_key, &graph, truncated);
        prop_assert!(
            matches!(
                outcome,
                Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
            ),
            "truncated envelope must be refused, got {outcome:?}"
        );
    }

    #[test]
    fn prop_non_envelope_body_claim_and_non_claim_partition(
        suffix in "[a-zA-Z0-9 _-]{0,48}",
        verifying_key in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        unrelated_id in any::<[u8; 32]>(),
    ) {
        let body = format!("non-cbor-record-body:{suffix}").into_bytes();
        let digest_id = *blake3::hash(&body).as_bytes();
        prop_assume!(unrelated_id != digest_id);

        prop_assert!(is_joined_record(&digest_id, &body));
        prop_assert_eq!(
            check_join(&digest_id, &verifying_key, &graph, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );
        prop_assert!(!is_joined_record(&unrelated_id, &body));
        prop_assert_eq!(
            check_join(&unrelated_id, &verifying_key, &graph, &body),
            Err(JoinRefusal::EventIdMismatch)
        );
    }
}
