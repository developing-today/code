//! Property-based tests for `id_sync::federation::record_join`.
//!
//! Covers D14 joined-record detection (`is_joined_record`) and full admission
//! validation (`check_join`) across valid signed `GraphRecord` envelopes,
//! `EventIdMismatch`, `ObjectMismatch`, `SignerMismatch`, `BodyNotEnvelope`,
//! and tampered content-addressed payloads.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_nonempty_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9/_-]{1,24}"
}

fn sign_sample_record(
    graph: [u8; 32],
    namespace: &str,
    author: &str,
    subject: &[u8],
    predicate: &[u8],
    object: &[u8],
    key: &SigningKey,
) -> Result<Vec<u8>, String> {
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, subject.to_vec()),
            Term::typed(2, predicate.to_vec()),
            Term::typed(3, object.to_vec()),
        )],
    );
    let signed = record
        .sign(namespace, author, key)
        .map_err(|err| format!("{err:?}"))?;
    signed
        .envelope
        .canonical_bytes()
        .map_err(|err| format!("{err:?}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_valid_joined_record_admitted_and_mismatches_refused(
        signer_seed in arb_bytes32(),
        other_seed in arb_bytes32(),
        graph in arb_bytes32(),
        other_graph in arb_bytes32(),
        wrong_event in arb_bytes32(),
        namespace in arb_nonempty_ident(),
        author in arb_nonempty_ident(),
        subject in prop::collection::vec(any::<u8>(), 1..=32),
        predicate in prop::collection::vec(any::<u8>(), 1..=32),
        object in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(signer_seed != other_seed);
        prop_assume!(graph != other_graph);

        let key = SigningKey::from_bytes(&signer_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let vk = key.verifying_key().to_bytes();
        let other_vk = other_key.verifying_key().to_bytes();

        let bytes = match sign_sample_record(
            graph,
            &namespace,
            &author,
            &subject,
            &predicate,
            &object,
            &key,
        ) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "sign_sample_record failed: {err}");
                return Ok(());
            }
        };
        let event_id = *blake3::hash(&bytes).as_bytes();
        prop_assume!(wrong_event != event_id);

        // Valid join passes both detection and admission.
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph, &bytes), Ok(()));

        // Wrong event ID still claims the join (decodable envelope) and fails with EventIdMismatch.
        prop_assert!(is_joined_record(&wrong_event, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event, &vk, &graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Wrong logical graph fails with ObjectMismatch.
        prop_assert_eq!(
            check_join(&event_id, &vk, &other_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // Wrong verifying key fails with SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );

        // Flipping any byte in the canonical envelope and re-hashing must be refused.
        let mut mutated = bytes;
        if let Some(last) = mutated.last_mut() {
            *last ^= 0x01;
        }
        let mutated_id = *blake3::hash(&mutated).as_bytes();
        prop_assert!(is_joined_record(&mutated_id, &mutated));
        let res = check_join(&mutated_id, &vk, &graph, &mutated);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));
    }

    #[test]
    fn prop_non_envelope_body_behavior(
        body in prop::collection::vec(any::<u8>(), 0..=64),
        unrelated_event in arb_bytes32(),
        vk in arb_bytes32(),
        graph in arb_bytes32(),
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        prop_assume!(unrelated_event != digest);

        // Any body addressed by its own BLAKE3 digest claims the join.
        prop_assert!(is_joined_record(&digest, &body));

        // Arbitrary small random bytes are not valid signed envelopes.
        let res = check_join(&digest, &vk, &graph, &body);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));

        // Under an unrelated event_id, a non-envelope body does not claim the join.
        if !is_joined_record(&unrelated_event, &body) {
            prop_assert_eq!(
                check_join(&unrelated_event, &vk, &graph, &body),
                Err(JoinRefusal::EventIdMismatch)
            );
        }
    }
}
