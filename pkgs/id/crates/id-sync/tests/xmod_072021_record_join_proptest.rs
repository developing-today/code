//! Property-based tests for `federation::record_join` admission checks,
//! join-claim detection, and `JoinRefusal` precedence ordering.
//!
//! Refs #12279, #12232, #4406.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::{Envelope as RecordEnvelope, LogicalGraphId};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_envelope(
    graph: [u8; 32],
    key: &SigningKey,
    subject: Vec<u8>,
    predicate: Vec<u8>,
    object: Vec<u8>,
) -> Result<RecordEnvelope, TestCaseError> {
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, subject),
            Term::typed(2, predicate),
            Term::typed(3, object),
        )],
    );
    let signed = record
        .sign("namespace/notes", "alice", key)
        .map_err(|err| TestCaseError::fail(format!("GraphRecord::sign failed: {err}")))?;
    Ok(signed.envelope)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_valid_signed_graph_record_claims_and_passes_join(
        graph in prop::array::uniform32(any::<u8>()),
        key_seed in prop::array::uniform32(any::<u8>()),
        subject in prop::collection::vec(any::<u8>(), 1..=32),
        predicate in prop::collection::vec(any::<u8>(), 1..=24),
        object in prop::collection::vec(any::<u8>(), 1..=48),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let vk = key.verifying_key().to_bytes();
        let envelope = build_signed_envelope(graph, &key, subject, predicate, object)?;
        let Ok(bytes) = envelope.canonical_bytes() else {
            return Err(TestCaseError::fail("canonical_bytes failed"));
        };
        let event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph, &bytes), Ok(()));
    }

    #[test]
    fn prop_event_id_mismatch_takes_precedence_over_other_mismatches(
        graph in prop::array::uniform32(any::<u8>()),
        key_seed in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        flip_byte in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let vk = key.verifying_key().to_bytes();
        let envelope = build_signed_envelope(
            graph,
            &key,
            b"urn:note:1".to_vec(),
            b"body".to_vec(),
            payload,
        )?;
        let Ok(bytes) = envelope.canonical_bytes() else {
            return Err(TestCaseError::fail("canonical_bytes failed"));
        };
        let mut bad_event_id = *blake3::hash(&bytes).as_bytes();
        bad_event_id[flip_byte] ^= flip_mask;

        let mut bad_graph = graph;
        bad_graph[0] ^= 0xff;
        let mut bad_vk = vk;
        bad_vk[0] ^= 0xff;

        // Still claims the join because the body decodes as a RecordEnvelope.
        prop_assert!(is_joined_record(&bad_event_id, &bytes));
        prop_assert_eq!(
            check_join(&bad_event_id, &bad_vk, &bad_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn prop_object_and_signer_mismatches_refused_in_order(
        graph in prop::array::uniform32(any::<u8>()),
        key_seed in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let vk = key.verifying_key().to_bytes();
        let envelope = build_signed_envelope(
            graph,
            &key,
            b"urn:note:2".to_vec(),
            b"body".to_vec(),
            payload,
        )?;
        let Ok(bytes) = envelope.canonical_bytes() else {
            return Err(TestCaseError::fail("canonical_bytes failed"));
        };
        let event_id = *blake3::hash(&bytes).as_bytes();

        let mut wrong_graph = graph;
        wrong_graph[flip_idx] ^= flip_mask;
        let mut wrong_vk = vk;
        wrong_vk[flip_idx] ^= flip_mask;

        // Object mismatch is checked before signer mismatch.
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
        // With matching object, wrong signer is refused as SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn prop_tampered_envelope_key_refused_as_body_not_valid_record(
        graph in prop::array::uniform32(any::<u8>()),
        key_seed in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let envelope = build_signed_envelope(
            graph,
            &key,
            b"urn:note:3".to_vec(),
            b"body".to_vec(),
            payload,
        )?;

        let mut tampered_env = envelope;
        tampered_env.body.key[flip_idx] ^= flip_mask;
        let tampered_vk = tampered_env.body.key;
        let Ok(tampered_bytes) = tampered_env.canonical_bytes() else {
            return Err(TestCaseError::fail("tampered canonical_bytes failed"));
        };
        let tampered_event_id = *blake3::hash(&tampered_bytes).as_bytes();

        prop_assert!(is_joined_record(&tampered_event_id, &tampered_bytes));
        prop_assert_eq!(
            check_join(&tampered_event_id, &tampered_vk, &graph, &tampered_bytes),
            Err(JoinRefusal::BodyNotValidRecord)
        );
    }

    #[test]
    fn prop_non_envelope_body_digest_claims_join_and_fails_body_not_envelope(
        body in prop::collection::vec(any::<u8>(), 0..=64),
        vk in prop::array::uniform32(any::<u8>()),
        graph in prop::array::uniform32(any::<u8>()),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        prop_assume!(RecordEnvelope::decode(&body).is_err());

        let matching_event_id = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&matching_event_id, &body));
        prop_assert_eq!(
            check_join(&matching_event_id, &vk, &graph, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        let mut unrelated_event_id = matching_event_id;
        unrelated_event_id[flip_idx] ^= flip_mask;
        prop_assert!(!is_joined_record(&unrelated_event_id, &body));
        prop_assert_eq!(
            check_join(&unrelated_event_id, &vk, &graph, &body),
            Err(JoinRefusal::EventIdMismatch)
        );
    }
}

#[test]
fn join_refusal_variants_are_distinct_and_debug_copy() {
    let variants = [
        JoinRefusal::BodyNotEnvelope,
        JoinRefusal::BodyNotValidRecord,
        JoinRefusal::EventIdMismatch,
        JoinRefusal::ObjectMismatch,
        JoinRefusal::SignerMismatch,
    ];
    let mut labels = BTreeSet::new();
    for &variant in &variants {
        let copied = variant;
        assert_eq!(variant, copied);
        let dbg = format!("{variant:?}");
        assert!(!dbg.is_empty());
        assert!(labels.insert(dbg));
    }
    assert_eq!(labels.len(), 5);
}
