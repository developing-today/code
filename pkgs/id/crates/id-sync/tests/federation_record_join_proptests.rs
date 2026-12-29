//! Property-based tests for `id_sync::federation::record_join`.
//!
//! Covers `is_joined_record` detection and `check_join` admission invariants:
//! valid signed `GraphRecord` acceptance, `EventIdMismatch`, `BodyNotEnvelope`,
//! `BodyNotValidRecord`, `ObjectMismatch`, and `SignerMismatch`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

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
    let signed = record.sign("namespace/notes", "alice", signer).unwrap();
    signed.envelope.canonical_bytes().unwrap()
}

proptest! {
    #[test]
    fn prop_valid_signed_graph_record_passes_join_and_mismatches_fail_closed(
        signer_seed in 1u8..=120,
        other_seed in 121u8..=240,
        graph in any::<[u8; 32]>(),
        subject in prop::collection::vec(any::<u8>(), 1..24),
        value in prop::collection::vec(any::<u8>(), 1..48),
        flip in 1u8..=255,
    ) {
        let sk = key(signer_seed);
        let pk = sk.verifying_key().to_bytes();
        let other_pk = key(other_seed).verifying_key().to_bytes();

        let bytes = signed_record_bytes(&sk, graph, &subject, &value);
        let event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &pk, &graph, &bytes), Ok(()));

        // Wrong event_id -> EventIdMismatch.
        let mut bad_event = event_id;
        bad_event[0] ^= flip;
        prop_assert!(is_joined_record(&bad_event, &bytes));
        prop_assert_eq!(
            check_join(&bad_event, &pk, &graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Wrong object_id -> ObjectMismatch.
        let mut bad_graph = graph;
        bad_graph[0] ^= flip;
        prop_assert_eq!(
            check_join(&event_id, &pk, &bad_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // Wrong verifying key -> SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &other_pk, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn prop_arbitrary_non_envelope_addressed_by_digest_fails_body_not_envelope(
        body in prop::collection::vec(any::<u8>(), 1..64),
        graph in any::<[u8; 32]>(),
        pk in any::<[u8; 32]>(),
    ) {
        // Ensure body is not accidentally a valid CBOR envelope by prefixing ASCII text.
        let mut raw = b"plain:".to_vec();
        raw.extend_from_slice(&body);
        let event_id = *blake3::hash(&raw).as_bytes();

        prop_assert!(is_joined_record(&event_id, &raw));
        prop_assert_eq!(
            check_join(&event_id, &pk, &graph, &raw),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        // Unrelated event_id on non-envelope body does not claim the join.
        let mut unrelated = event_id;
        unrelated[0] ^= 0xff;
        prop_assert!(!is_joined_record(&unrelated, &raw));
    }
}
