//! Property-based tests for [`id_sync::federation::record_join`].
//!
//! Covers [`is_joined_record`] detection, valid [`check_join`] admission
//! over arbitrary signed [`GraphRecord`] payloads, and every [`JoinRefusal`]
//! error path (`EventIdMismatch`, `BodyNotEnvelope`, `BodyNotValidRecord`,
//! `ObjectMismatch`, and `SignerMismatch`).

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn check_join_accepts_valid_signed_record_and_rejects_every_join_mismatch(
        signer_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        other_graph in any::<[u8; 32]>(),
        subject in prop::collection::vec(any::<u8>(), 1..=24),
        predicate in prop::collection::vec(any::<u8>(), 1..=24),
        object in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        prop_assume!(signer_seed != other_seed);
        prop_assume!(graph_id != other_graph);

        let signing_key = SigningKey::from_bytes(&signer_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let vk = signing_key.verifying_key().to_bytes();
        let other_vk = other_key.verifying_key().to_bytes();

        let record = GraphRecord::new(
            LogicalGraphId::new(graph_id),
            vec![Triple::new(
                Term::typed(1, subject),
                Term::typed(2, predicate),
                Term::typed(3, object),
            )],
        );
        let signed = record
            .sign("namespace/audit", "producer", &signing_key)
            .map_err(|e| TestCaseError::fail(format!("record.sign failed: {e}")))?;
        let bytes = signed
            .envelope
            .canonical_bytes()
            .map_err(|e| TestCaseError::fail(format!("canonical_bytes failed: {e}")))?;
        let event_id = *blake3::hash(&bytes).as_bytes();

        // Valid joined record is detected and passes check_join.
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_id, &bytes), Ok(()));

        // 1. Wrong event_id -> EventIdMismatch (still detected as joined because body decodes as envelope).
        let mut wrong_event = event_id;
        wrong_event[0] ^= 0xFF;
        prop_assert!(is_joined_record(&wrong_event, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event, &vk, &graph_id, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // 2. Wrong object_id -> ObjectMismatch.
        prop_assert_eq!(
            check_join(&event_id, &vk, &other_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // 3. Wrong verifying_key -> SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &graph_id, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );

        // 4. Corrupted envelope signature under matching BLAKE3 event_id -> BodyNotValidRecord.
        let mut tampered_env = signed.envelope.clone();
        tampered_env.signature[0] ^= 0x01;
        let tampered_bytes = tampered_env
            .canonical_bytes()
            .map_err(|e| TestCaseError::fail(format!("tampered canonical_bytes failed: {e}")))?;
        let tampered_id = *blake3::hash(&tampered_bytes).as_bytes();
        prop_assert!(is_joined_record(&tampered_id, &tampered_bytes));
        prop_assert_eq!(
            check_join(&tampered_id, &vk, &graph_id, &tampered_bytes),
            Err(JoinRefusal::BodyNotValidRecord)
        );
    }

    #[test]
    fn non_envelope_body_addressed_by_its_blake3_digest_fails_as_body_not_envelope(
        raw in prop::collection::vec(any::<u8>(), 1..=64),
        vk in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
    ) {
        // Prefix with non-CBOR-envelope magic so RecordEnvelope::decode cannot succeed.
        let mut body = b"not-a-signed-envelope:".to_vec();
        body.extend_from_slice(&raw);
        let digest = *blake3::hash(&body).as_bytes();

        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &vk, &graph_id, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        let mut unrelated = digest;
        unrelated[0] ^= 0x55;
        prop_assert!(!is_joined_record(&unrelated, &body));
        prop_assert_eq!(
            check_join(&unrelated, &vk, &graph_id, &body),
            Err(JoinRefusal::EventIdMismatch)
        );
    }
}
