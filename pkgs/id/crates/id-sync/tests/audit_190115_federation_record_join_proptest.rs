//! Property-based tests for `id_sync::federation::record_join`.
//!
//! Covers `is_joined_record` claim detection, `check_join` admission for valid
//! signed `GraphRecord` envelopes, refusal classification (`BodyNotEnvelope`,
//! `EventIdMismatch`, `ObjectMismatch`, `SignerMismatch`), and check precedence.
//!
//! Refs #12232, #12279.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn flip_first_byte(mut bytes: [u8; 32]) -> [u8; 32] {
    bytes[0] ^= 0xFF;
    bytes
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// A canonically signed `GraphRecord` envelope addressed by its BLAKE3
    /// digest claims the join and passes `check_join`, while mismatches on
    /// event id, logical graph, or verifying key are refused with strict
    /// precedence (`EventIdMismatch` > `ObjectMismatch` > `SignerMismatch`).
    #[test]
    fn prop_valid_joined_record_and_mismatch_precedence(
        key_bytes in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        namespace in "[a-z][a-z0-9/_-]{1,24}",
        author in "[a-z][a-z0-9_-]{1,16}",
        subject in "[a-z0-9:_-]{1,24}",
        predicate in "[a-z0-9:_-]{1,16}",
        object in "[a-zA-Z0-9 _-]{0,32}",
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let record = GraphRecord::new(
            LogicalGraphId::new(graph),
            vec![Triple::new(
                Term::typed(1, subject.into_bytes()),
                Term::typed(2, predicate.into_bytes()),
                Term::typed(3, object.into_bytes()),
            )],
        );
        let signed = record
            .sign(&namespace, &author, &key)
            .map_err(|err| TestCaseError::fail(format!("record.sign failed: {err}")))?;
        let bytes = signed
            .envelope
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err}")))?;

        let event_id = *blake3::hash(&bytes).as_bytes();
        let verifying_key = key.verifying_key().to_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &verifying_key, &graph, &bytes), Ok(()));

        let bad_event = flip_first_byte(event_id);
        let bad_graph = flip_first_byte(graph);
        let bad_signer = flip_first_byte(verifying_key);

        // Decodable envelope still claims the join even with a wrong event id.
        prop_assert!(is_joined_record(&bad_event, &bytes));
        prop_assert_eq!(
            check_join(&bad_event, &verifying_key, &graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
        prop_assert_eq!(
            check_join(&bad_event, &bad_signer, &bad_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
        prop_assert_eq!(
            check_join(&event_id, &verifying_key, &bad_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
        prop_assert_eq!(
            check_join(&event_id, &bad_signer, &bad_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
        prop_assert_eq!(
            check_join(&event_id, &bad_signer, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    /// Plain non-envelope payloads claim the join only when addressed by their
    /// own BLAKE3 digest (yielding `BodyNotEnvelope`), and claim nothing under
    /// an unrelated event id (yielding `EventIdMismatch` if checked directly).
    #[test]
    fn prop_non_envelope_body_claim_and_refusal(
        payload in "plain-body-[a-z0-9_-]{1,48}",
        graph in any::<[u8; 32]>(),
        signer in any::<[u8; 32]>(),
    ) {
        let bytes = payload.as_bytes();
        let digest = *blake3::hash(bytes).as_bytes();
        let other = flip_first_byte(digest);

        prop_assert!(is_joined_record(&digest, bytes));
        prop_assert_eq!(
            check_join(&digest, &signer, &graph, bytes),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        prop_assert!(!is_joined_record(&other, bytes));
        prop_assert_eq!(
            check_join(&other, &signer, &graph, bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }
}
