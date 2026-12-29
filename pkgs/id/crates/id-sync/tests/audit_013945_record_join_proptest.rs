//! Property-based audit suite for `id-sync` `federation::record_join`.
//!
//! Covers valid joined-record detection and admission, `EventIdMismatch`
//! precedence, `ObjectMismatch` vs `SignerMismatch` refusal ordering,
//! tampered-envelope rejection under recomputed BLAKE3 digests, and
//! non-envelope body handling (Refs #12279, #12232).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9/_-]{1,18}"
}

fn non_empty_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=32)
}

fn build_signed_record_bytes(
    key: &SigningKey,
    graph: [u8; 32],
    namespace: &str,
    author: &str,
    subj: Vec<u8>,
    pred: Vec<u8>,
    obj: Vec<u8>,
) -> Vec<u8> {
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, subj),
            Term::typed(2, pred),
            Term::typed(3, obj),
        )],
    );
    let signed = record
        .sign(namespace, author, key)
        .expect("signing a well-formed GraphRecord must succeed");
    signed
        .envelope
        .canonical_bytes()
        .expect("canonical_bytes must succeed")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn valid_signed_record_join_is_detected_and_accepted(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        namespace in ident_strategy(),
        author in ident_strategy(),
        subj in non_empty_bytes(),
        pred in non_empty_bytes(),
        obj in non_empty_bytes(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let bytes = build_signed_record_bytes(&key, graph, &namespace, &author, subj, pred, obj);
        let event_id = *blake3::hash(&bytes).as_bytes();
        let verifying_key = key.verifying_key().to_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &verifying_key, &graph, &bytes), Ok(()));
    }

    #[test]
    fn event_id_mismatch_precedes_other_join_checks(
        key_seed in any::<[u8; 32]>(),
        wrong_key in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        wrong_graph in any::<[u8; 32]>(),
        wrong_event_id in any::<[u8; 32]>(),
        subj in non_empty_bytes(),
        pred in non_empty_bytes(),
        obj in non_empty_bytes(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let bytes = build_signed_record_bytes(&key, graph, "ns/audit", "alice", subj, pred, obj);
        let true_event_id = *blake3::hash(&bytes).as_bytes();
        prop_assume!(wrong_event_id != true_event_id);

        // Decodable record envelope still claims the join even with a mismatched event_id.
        prop_assert!(is_joined_record(&wrong_event_id, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event_id, &wrong_key, &wrong_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn object_mismatch_and_signer_mismatch_refusals(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        wrong_graph in any::<[u8; 32]>(),
        subj in non_empty_bytes(),
        pred in non_empty_bytes(),
        obj in non_empty_bytes(),
    ) {
        prop_assume!(graph != wrong_graph);
        let key = SigningKey::from_bytes(&key_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let verifying_key = key.verifying_key().to_bytes();
        let wrong_verifying_key = other_key.verifying_key().to_bytes();
        prop_assume!(verifying_key != wrong_verifying_key);

        let bytes = build_signed_record_bytes(&key, graph, "ns/audit", "bob", subj, pred, obj);
        let event_id = *blake3::hash(&bytes).as_bytes();

        // ObjectMismatch takes precedence over SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &wrong_verifying_key, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
        // Matching graph with wrong verifying key yields SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &wrong_verifying_key, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn tampered_envelope_bytes_rejected_even_with_recomputed_event_id(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        subj in non_empty_bytes(),
        pred in non_empty_bytes(),
        obj in non_empty_bytes(),
        flip_pos in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let verifying_key = key.verifying_key().to_bytes();
        let mut bytes = build_signed_record_bytes(&key, graph, "ns/audit", "carol", subj, pred, obj);
        let idx = flip_pos % bytes.len();
        bytes[idx] ^= flip_mask;
        let recomputed_event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&recomputed_event_id, &bytes));
        let res = check_join(&recomputed_event_id, &verifying_key, &graph, &bytes);
        prop_assert!(
            matches!(
                res,
                Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
            ),
            "tampered envelope must fail decode or signature verification, got {res:?}"
        );
    }

    #[test]
    fn non_envelope_body_detection_and_refusal(
        suffix in "[a-zA-Z0-9 _-]{1,48}",
        verifying_key in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        unrelated_id in any::<[u8; 32]>(),
    ) {
        let body = format!("plain-text-not-cbor-envelope:{suffix}").into_bytes();
        let digest_id = *blake3::hash(&body).as_bytes();
        prop_assume!(unrelated_id != digest_id);

        // Addressed by its own BLAKE3 digest -> claims join, refused as BodyNotEnvelope.
        prop_assert!(is_joined_record(&digest_id, &body));
        prop_assert_eq!(
            check_join(&digest_id, &verifying_key, &graph, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        // Unrelated event_id with non-envelope body -> does not claim join; check_join refuses EventIdMismatch.
        prop_assert!(!is_joined_record(&unrelated_id, &body));
        prop_assert_eq!(
            check_join(&unrelated_id, &verifying_key, &graph, &body),
            Err(JoinRefusal::EventIdMismatch)
        );
    }
}
