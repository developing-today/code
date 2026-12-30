//! Property-based tests for `id_sync::federation::record_join`
//! (Refs #12279, #12232).
//!
//! Exercises joined-record detection (`is_joined_record`) and admission
//! validation (`check_join`, `JoinRefusal`) across arbitrary Ed25519 keys,
//! logical graph IDs, signed graph records, mismatched event/object/signer
//! fields, tampered envelope bytes, and non-envelope payloads.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record_bytes(
    key_seed: [u8; 32],
    graph_bytes: [u8; 32],
    subject: &str,
    predicate: &str,
    object: &str,
) -> Result<(Vec<u8>, [u8; 32], [u8; 32]), TestCaseError> {
    let key = SigningKey::from_bytes(&key_seed);
    let vk = key.verifying_key().to_bytes();
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_bytes),
        vec![Triple::new(
            Term::typed(1, subject.as_bytes().to_vec()),
            Term::typed(2, predicate.as_bytes().to_vec()),
            Term::typed(3, object.as_bytes().to_vec()),
        )],
    );
    let signed = record
        .sign("namespace/notes", "alice", &key)
        .map_err(|err| TestCaseError::fail(format!("GraphRecord::sign failed: {err}")))?;
    let bytes = signed
        .envelope
        .canonical_bytes()
        .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err}")))?;
    let event_id = *blake3::hash(&bytes).as_bytes();
    Ok((bytes, event_id, vk))
}

proptest! {
    #[test]
    fn prop_valid_joined_record_claims_and_passes_check_join(
        key_seed in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        subject in "urn:note:[a-z0-9]{1,16}",
        predicate in "[a-z]{1,12}",
        object in "[a-zA-Z0-9 _.-]{1,32}",
    ) {
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_seed, graph_bytes, &subject, &predicate, &object)?;

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_bytes, &bytes), Ok(()));
    }

    #[test]
    fn prop_wrong_event_id_rejected_as_event_id_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        wrong_event_id in any::<[u8; 32]>(),
        object in "[a-z0-9]{1,20}",
    ) {
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_seed, graph_bytes, "urn:note:ev", "body", &object)?;
        prop_assume!(wrong_event_id != event_id);

        prop_assert!(is_joined_record(&wrong_event_id, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event_id, &vk, &graph_bytes, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn prop_wrong_object_id_rejected_as_object_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        wrong_graph in any::<[u8; 32]>(),
        object in "[a-z0-9]{1,20}",
    ) {
        prop_assume!(wrong_graph != graph_bytes);
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_seed, graph_bytes, "urn:note:obj", "body", &object)?;

        prop_assert_eq!(
            check_join(&event_id, &vk, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }

    #[test]
    fn prop_wrong_verifying_key_rejected_as_signer_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        wrong_vk in any::<[u8; 32]>(),
        object in "[a-z0-9]{1,20}",
    ) {
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_seed, graph_bytes, "urn:note:sig", "body", &object)?;
        prop_assume!(wrong_vk != vk);

        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &graph_bytes, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn prop_mutated_envelope_bytes_never_pass_check_join(
        key_seed in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        object in "[a-z0-9]{1,20}",
        flip_offset in 0usize..512usize,
        xor_mask in 1u8..=255u8,
    ) {
        let (mut bytes, _orig_event_id, vk) =
            build_signed_record_bytes(key_seed, graph_bytes, "urn:note:mut", "body", &object)?;
        let idx = flip_offset % bytes.len();
        bytes[idx] ^= xor_mask;
        let mutated_event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&mutated_event_id, &bytes));
        let res = check_join(&mutated_event_id, &vk, &graph_bytes, &bytes);
        prop_assert!(
            matches!(
                res,
                Err(
                    JoinRefusal::BodyNotEnvelope
                        | JoinRefusal::BodyNotValidRecord
                        | JoinRefusal::EventIdMismatch
                        | JoinRefusal::ObjectMismatch
                        | JoinRefusal::SignerMismatch
                )
            ),
            "mutated signed envelope bytes must not pass check_join, got {res:?}"
        );
    }

    #[test]
    fn prop_non_envelope_bytes_claim_join_only_under_own_blake3_digest(
        tail in proptest::collection::vec(any::<u8>(), 0..=48),
        other_event_id in any::<[u8; 32]>(),
        vk in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
    ) {
        let mut body = Vec::with_capacity(1 + tail.len());
        body.push(b'!');
        body.extend_from_slice(&tail);

        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &vk, &graph_bytes, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        if other_event_id != digest {
            prop_assert!(!is_joined_record(&other_event_id, &body));
            prop_assert_eq!(
                check_join(&other_event_id, &vk, &graph_bytes, &body),
                Err(JoinRefusal::EventIdMismatch)
            );
        }
    }
}
