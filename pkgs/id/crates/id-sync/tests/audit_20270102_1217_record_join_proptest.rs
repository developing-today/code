//! Property-based audit tests for [`id_sync::federation::record_join`].
//!
//! Covers [`is_joined_record`] carrier detection, [`check_join`] admission for
//! valid signed [`GraphRecord`] envelopes, exact refusal variants
//! (`EventIdMismatch`, `ObjectMismatch`, `SignerMismatch`, `BodyNotEnvelope`,
//! `BodyNotValidRecord`), refusal precedence, and rehashed tampered bodies.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_term_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=48)
}

fn build_signed_record(
    secret_key: [u8; 32],
    graph_id: [u8; 32],
    subject: Vec<u8>,
    predicate: Vec<u8>,
    object: Vec<u8>,
) -> Result<([u8; 32], [u8; 32], Vec<u8>), TestCaseError> {
    let key = SigningKey::from_bytes(&secret_key);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_id),
        vec![Triple::new(
            Term::typed(1, subject),
            Term::typed(2, predicate),
            Term::typed(3, object),
        )],
    );
    let signed = record
        .sign("namespace/audit", "auditor", &key)
        .map_err(|err| TestCaseError::fail(format!("GraphRecord::sign failed: {err:?}")))?;
    let bytes = signed
        .envelope
        .canonical_bytes()
        .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err:?}")))?;
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk = key.verifying_key().to_bytes();
    Ok((event_id, vk, bytes))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Valid signed `GraphRecord` envelopes are always recognized by
    /// `is_joined_record` and admitted by `check_join`.
    #[test]
    fn valid_signed_record_admits_cleanly(
        secret_key in arb_bytes32(),
        graph_id in arb_bytes32(),
        subject in arb_term_bytes(),
        predicate in arb_term_bytes(),
        object in arb_term_bytes(),
    ) {
        let (event_id, vk, bytes) =
            build_signed_record(secret_key, graph_id, subject, predicate, object)?;
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_id, &bytes), Ok(()));
    }

    /// Flipping any single bit in `event_id`, `object_id`, or `verifying_key`
    /// triggers the exact expected `JoinRefusal` and preserves strict
    /// precedence (`EventIdMismatch` > `ObjectMismatch` > `SignerMismatch`).
    #[test]
    fn join_refusal_variants_and_precedence(
        secret_key in arb_bytes32(),
        graph_id in arb_bytes32(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let (event_id, vk, bytes) = build_signed_record(
            secret_key,
            graph_id,
            b"urn:audit:s".to_vec(),
            b"urn:audit:p".to_vec(),
            b"urn:audit:o".to_vec(),
        )?;

        let mut bad_event = event_id;
        bad_event[flip_idx] ^= flip_mask;
        let mut bad_graph = graph_id;
        bad_graph[flip_idx] ^= flip_mask;
        let mut bad_vk = vk;
        bad_vk[flip_idx] ^= flip_mask;

        // Even with a wrong event_id, a decodable record envelope still claims the join.
        prop_assert!(is_joined_record(&bad_event, &bytes));

        prop_assert_eq!(
            check_join(&bad_event, &bad_vk, &bad_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
        prop_assert_eq!(
            check_join(&event_id, &bad_vk, &bad_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
        prop_assert_eq!(
            check_join(&event_id, &bad_vk, &graph_id, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    /// Arbitrary non-envelope bytes addressed by their own BLAKE3 digest claim
    /// the join and fail with `BodyNotEnvelope` (or `BodyNotValidRecord`),
    /// whereas an unrelated event_id claims nothing when bytes are not a valid envelope.
    #[test]
    fn non_envelope_body_carrier_and_refusal(
        body in prop::collection::vec(any::<u8>(), 0..=96),
        vk in arb_bytes32(),
        graph_id in arb_bytes32(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));

        let res = check_join(&digest, &vk, &graph_id, &body);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));

        let mut unrelated = digest;
        unrelated[0] ^= flip_mask;
        if matches!(res, Err(JoinRefusal::BodyNotEnvelope)) {
            prop_assert!(!is_joined_record(&unrelated, &body));
        }
    }

    /// Tampering any byte of a canonical signed record envelope and rehashing
    /// the event_id is always refused at admission.
    #[test]
    fn tampered_rehashed_envelope_is_refused(
        secret_key in arb_bytes32(),
        graph_id in arb_bytes32(),
        pos_seed in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let (_event_id, vk, mut bytes) = build_signed_record(
            secret_key,
            graph_id,
            b"urn:audit:tamper".to_vec(),
            b"body".to_vec(),
            b"payload".to_vec(),
        )?;
        let idx = pos_seed % bytes.len();
        bytes[idx] ^= flip_mask;
        let rehashed = *blake3::hash(&bytes).as_bytes();
        prop_assert!(check_join(&rehashed, &vk, &graph_id, &bytes).is_err());
    }
}
