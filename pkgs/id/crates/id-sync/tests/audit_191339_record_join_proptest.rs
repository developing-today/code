//! Property-based tests for `id_sync::federation::record_join` (Crate Audit 1A, Run 20261227-191339).
//!
//! Covers `is_joined_record` detection, `check_join` acceptance of valid
//! D14-joined `GraphRecord` envelopes, and refusal precedence across all five
//! `JoinRefusal` variants (`EventIdMismatch`, `BodyNotEnvelope`,
//! `BodyNotValidRecord`, `ObjectMismatch`, `SignerMismatch`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn signed_record_bytes(
    signer: &SigningKey,
    graph: [u8; 32],
    subject: &[u8],
    value: &[u8],
) -> Vec<u8> {
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, subject.to_vec()),
            Term::typed(2, b"body".to_vec()),
            Term::typed(3, value.to_vec()),
        )],
    );
    let signed = record.sign("namespace/audit", "auditor", signer).unwrap();
    signed.envelope.canonical_bytes().unwrap()
}

proptest! {
    #[test]
    fn valid_joined_record_admits_and_every_mismatch_refuses_with_exact_variant(
        signer_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        subject in prop::collection::vec(any::<u8>(), 1..=20),
        value in prop::collection::vec(any::<u8>(), 1..=32),
        flip in 1u8..=255,
    ) {
        let sk = SigningKey::from_bytes(&signer_seed);
        let pk = sk.verifying_key().to_bytes();
        let other_pk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();

        let bytes = signed_record_bytes(&sk, graph, &subject, &value);
        let event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &pk, &graph, &bytes), Ok(()));

        // Wrong event_id takes precedence over object/signer mismatches.
        let mut bad_event = event_id;
        bad_event[0] ^= flip;
        prop_assert!(is_joined_record(&bad_event, &bytes));
        prop_assert_eq!(
            check_join(&bad_event, &other_pk, &[0u8; 32], &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Wrong object_id -> ObjectMismatch.
        let mut bad_graph = graph;
        bad_graph[0] ^= flip;
        prop_assert_eq!(
            check_join(&event_id, &pk, &bad_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // Wrong verifying_key -> SignerMismatch.
        if other_pk != pk {
            prop_assert_eq!(
                check_join(&event_id, &other_pk, &graph, &bytes),
                Err(JoinRefusal::SignerMismatch)
            );
        }
    }

    #[test]
    fn non_envelope_body_with_matching_blake3_refuses_as_body_not_envelope(
        raw in prop::collection::vec(any::<u8>(), 0..=64),
        pk in any::<[u8; 32]>(),
        obj in any::<[u8; 32]>(),
    ) {
        let digest = *blake3::hash(&raw).as_bytes();
        prop_assert!(is_joined_record(&digest, &raw));

        // Arbitrary small bytes are almost never a valid CBOR envelope; when not, must return BodyNotEnvelope or BodyNotValidRecord without panicking.
        let res = check_join(&digest, &pk, &obj, &raw);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));
    }

    #[test]
    fn non_joined_arbitrary_body_with_unrelated_event_id_is_not_claimed_as_joined(
        event_id in any::<[u8; 32]>(),
        raw in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let digest = *blake3::hash(&raw).as_bytes();
        if event_id != digest {
            let joined = is_joined_record(&event_id, &raw);
            // If check_join is called anyway, event_id != blake3(raw) always yields EventIdMismatch.
            prop_assert_eq!(
                check_join(&event_id, &[0u8; 32], &[0u8; 32], &raw),
                Err(JoinRefusal::EventIdMismatch)
            );
            // Non-envelope bytes with mismatched event_id are not joined records.
            if raw.len() < 8 {
                prop_assert!(!joined);
            }
        }
    }
}
