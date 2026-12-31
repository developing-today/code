//! Property-based tests for `federation::record_join` (Refs #12279).
//!
//! Covers `is_joined_record` content-address and envelope detection,
//! `check_join` acceptance of canonical signed `GraphRecord` envelopes,
//! exact refusal classification (`BodyNotEnvelope`, `EventIdMismatch`,
//! `ObjectMismatch`, `SignerMismatch`), and refusal precedence order.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::{Envelope as RecordEnvelope, LogicalGraphId};
use id_sync::federation::slices::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn non_envelope_bytes_claim_join_iff_event_id_equals_blake3(
        body in prop::collection::vec(any::<u8>(), 0..128),
        vk in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        flip_idx in 0usize..32,
        flip in 1u8..=u8::MAX,
    ) {
        prop_assume!(RecordEnvelope::decode(&body).is_err());

        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &vk, &graph, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        let mut wrong_event = digest;
        wrong_event[flip_idx] ^= flip;
        prop_assert!(!is_joined_record(&wrong_event, &body));
        prop_assert_eq!(
            check_join(&wrong_event, &vk, &graph, &body),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn valid_signed_record_passes_check_join_and_claims_join(
        seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        subject in prop::collection::vec(any::<u8>(), 1..32),
        predicate in prop::collection::vec(any::<u8>(), 1..32),
        object in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key().to_bytes();
        let record = GraphRecord::new(
            LogicalGraphId::new(graph),
            vec![Triple::new(
                Term::typed(1, subject),
                Term::typed(2, predicate),
                Term::typed(3, object),
            )],
        );
        let Ok(signed) = record.sign("namespace/notes", "alice", &key) else {
            prop_assert!(false, "signing GraphRecord must succeed");
            return Ok(());
        };
        let Ok(bytes) = signed.envelope.canonical_bytes() else {
            prop_assert!(false, "canonical_bytes must succeed");
            return Ok(());
        };
        let event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph, &bytes), Ok(()));
    }

    #[test]
    fn mismatched_event_id_object_or_signer_returns_exact_refusal(
        seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        idx in 0usize..32,
        flip in 1u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key().to_bytes();
        let record = GraphRecord::new(
            LogicalGraphId::new(graph),
            vec![Triple::new(
                Term::typed(1, b"urn:item:1".to_vec()),
                Term::typed(2, b"payload".to_vec()),
                Term::typed(3, payload),
            )],
        );
        let Ok(signed) = record.sign("namespace/notes", "alice", &key) else {
            prop_assert!(false, "signing GraphRecord must succeed");
            return Ok(());
        };
        let Ok(bytes) = signed.envelope.canonical_bytes() else {
            prop_assert!(false, "canonical_bytes must succeed");
            return Ok(());
        };
        let event_id = *blake3::hash(&bytes).as_bytes();

        // Wrong event_id still claims the join (decodable envelope) and fails with EventIdMismatch.
        let mut wrong_event = event_id;
        wrong_event[idx] ^= flip;
        prop_assert!(is_joined_record(&wrong_event, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event, &vk, &graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Wrong object_id fails with ObjectMismatch.
        let mut wrong_graph = graph;
        wrong_graph[idx] ^= flip;
        prop_assert_eq!(
            check_join(&event_id, &vk, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // Wrong verifying_key fails with SignerMismatch.
        let mut wrong_vk = vk;
        wrong_vk[idx] ^= flip;
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );

        // Precedence: EventIdMismatch beats ObjectMismatch and SignerMismatch;
        // ObjectMismatch beats SignerMismatch.
        prop_assert_eq!(
            check_join(&wrong_event, &wrong_vk, &wrong_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }
}
