//! Property-based audit suite for `id_sync::federation::record_join`
//! (Refs #4406, #25105).
//!
//! Covers D14 joined-record detection (`is_joined_record`) and admission checks
//! (`check_join`) across valid signed `GraphRecord` envelopes, `EventIdMismatch`,
//! `BodyNotEnvelope`, `BodyNotValidRecord`, `ObjectMismatch`, and `SignerMismatch`
//! refusal paths, plus refusal precedence ordering.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::{Envelope as RecordEnvelope, LogicalGraphId};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn make_signed_record(
    key_seed: [u8; 32],
    graph_id: [u8; 32],
    subj: &[u8],
    pred: &[u8],
    obj: &[u8],
) -> (Vec<u8>, [u8; 32], [u8; 32]) {
    let key = SigningKey::from_bytes(&key_seed);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_id),
        vec![Triple::new(
            Term::typed(1, subj.to_vec()),
            Term::typed(2, pred.to_vec()),
            Term::typed(3, obj.to_vec()),
        )],
    );
    let signed = record
        .sign("namespace/audit-0332", "proptest", &key)
        .expect("sign graph record");
    let bytes = signed
        .envelope
        .canonical_bytes()
        .expect("encode canonical envelope");
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk = key.verifying_key().to_bytes();
    (bytes, event_id, vk)
}

proptest! {
    #[test]
    fn valid_joined_record_is_detected_and_admitted(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        subj in prop::collection::vec(any::<u8>(), 1..=32),
        pred in prop::collection::vec(any::<u8>(), 1..=32),
        obj in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let (bytes, event_id, vk) = make_signed_record(key_seed, graph_id, &subj, &pred, &obj);
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_id, &bytes), Ok(()));
    }

    #[test]
    fn non_envelope_payload_detection_depends_strictly_on_blake3_claim(
        body in prop::collection::vec(any::<u8>(), 0..=128),
        xor_mask in 1_u8..=u8::MAX,
        vk in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
    ) {
        prop_assume!(RecordEnvelope::decode(&body).is_err());

        let exact_id = *blake3::hash(&body).as_bytes();
        let mut wrong_id = exact_id;
        wrong_id[0] ^= xor_mask;

        // Content-addressed body claims the join and fails with BodyNotEnvelope.
        prop_assert!(is_joined_record(&exact_id, &body));
        prop_assert_eq!(
            check_join(&exact_id, &vk, &graph_id, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        // Unrelated event id with non-envelope body does not claim the join,
        // and check_join refuses with EventIdMismatch first.
        prop_assert!(!is_joined_record(&wrong_id, &body));
        prop_assert_eq!(
            check_join(&wrong_id, &vk, &graph_id, &body),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn single_field_mismatches_trigger_exact_join_refusals(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        xor_byte in 1_u8..=u8::MAX,
        subj in prop::collection::vec(any::<u8>(), 1..=24),
        pred in prop::collection::vec(any::<u8>(), 1..=24),
        obj in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        prop_assume!(key_seed != other_seed);
        let (bytes, event_id, vk) = make_signed_record(key_seed, graph_id, &subj, &pred, &obj);

        // 1. EventIdMismatch takes precedence even when object_id and vk also differ.
        let mut bad_event_id = event_id;
        bad_event_id[0] ^= xor_byte;
        let mut bad_graph_id = graph_id;
        bad_graph_id[0] ^= xor_byte;
        let other_vk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();

        // Still detected as a joined record because body decodes as RecordEnvelope.
        prop_assert!(is_joined_record(&bad_event_id, &bytes));
        prop_assert_eq!(
            check_join(&bad_event_id, &other_vk, &bad_graph_id, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // 2. ObjectMismatch takes precedence over SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &bad_graph_id, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // 3. SignerMismatch when event_id and graph_id match but key differs.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &graph_id, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );

        // 4. Tampered envelope signature re-hashed to match event_id yields BodyNotValidRecord.
        let mut decoded = RecordEnvelope::decode(&bytes).expect("decode valid envelope");
        decoded.signature[0] ^= xor_byte;
        let tampered_bytes = decoded
            .canonical_bytes()
            .expect("re-encode tampered envelope");
        let tampered_id = *blake3::hash(&tampered_bytes).as_bytes();
        prop_assert!(is_joined_record(&tampered_id, &tampered_bytes));
        prop_assert_eq!(
            check_join(&tampered_id, &vk, &graph_id, &tampered_bytes),
            Err(JoinRefusal::BodyNotValidRecord)
        );
    }
}
