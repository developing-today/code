//! Property-based tests for `id_sync::federation::record_join` (Run 119 audit).
//!
//! Covers joined-record detection (`is_joined_record`), valid signed
//! `GraphRecord` admission (`check_join`), tamper detection, and exact
//! `JoinRefusal` error precedence.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::{Envelope as RecordEnvelope, LogicalGraphId};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn sign_graph_record(
    key_seed: [u8; 32],
    graph_id: [u8; 32],
    namespace: &str,
    author: &str,
    subject: &str,
    predicate: &str,
    object: &str,
) -> Option<(Vec<u8>, [u8; 32], [u8; 32])> {
    let key = SigningKey::from_bytes(&key_seed);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_id),
        vec![Triple::new(
            Term::typed(1, subject.as_bytes().to_vec()),
            Term::typed(2, predicate.as_bytes().to_vec()),
            Term::typed(3, object.as_bytes().to_vec()),
        )],
    );
    let signed = record.sign(namespace, author, &key).ok()?;
    let bytes = signed.envelope.canonical_bytes().ok()?;
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk = key.verifying_key().to_bytes();
    Some((bytes, event_id, vk))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Arbitrary non-envelope bytes claim the join iff `event_id` equals their
    /// BLAKE3 digest; when they claim it, `check_join` returns `BodyNotEnvelope`,
    /// otherwise `EventIdMismatch`.
    #[test]
    fn non_envelope_bytes_claim_join_iff_event_id_matches_digest(
        body in prop::collection::vec(any::<u8>(), 0..=256),
        verifying_key in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=u8::MAX,
    ) {
        prop_assume!(RecordEnvelope::decode(&body).is_err());

        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &verifying_key, &object_id, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        let mut wrong_id = digest;
        wrong_id[flip_idx] ^= flip_mask;
        prop_assert!(!is_joined_record(&wrong_id, &body));
        prop_assert_eq!(
            check_join(&wrong_id, &verifying_key, &object_id, &body),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    /// Valid signed `GraphRecord` canonical envelopes always claim the join
    /// and pass `check_join` when `event_id`, `verifying_key`, and `object_id`
    /// match the signed record.
    #[test]
    fn signed_graph_record_round_trips_and_passes_check_join(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        ns_suffix in "[a-z0-9_-]{1,16}",
        author in "[a-z0-9_-]{1,16}",
        subject in "urn:item:[a-z0-9]{1,12}",
        predicate in "[a-z]{1,12}",
        object in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let namespace = format!("namespace/{ns_suffix}");
        let Some((bytes, event_id, vk)) = sign_graph_record(
            key_seed,
            graph_id,
            &namespace,
            &author,
            &subject,
            &predicate,
            &object,
        ) else {
            prop_assert!(false, "valid GraphRecord must sign and encode");
            return Ok(());
        };

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_id, &bytes), Ok(()));
    }

    /// `check_join` enforces strict refusal precedence: `EventIdMismatch`
    /// beats all other errors; mutated bytes with recomputed `event_id` fail
    /// envelope/signature validation; `ObjectMismatch` beats `SignerMismatch`;
    /// and mismatched verifying keys return `SignerMismatch`.
    #[test]
    fn check_join_refusal_precedence_and_tamper_detection(
        key_seed in any::<[u8; 32]>(),
        graph_id in any::<[u8; 32]>(),
        flip_pos in 0usize..32,
        body_flip_idx in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let Some((bytes, event_id, vk)) = sign_graph_record(
            key_seed,
            graph_id,
            "namespace/notes",
            "alice",
            "urn:note:1",
            "body",
            "hello",
        ) else {
            prop_assert!(false, "valid GraphRecord must sign and encode");
            return Ok(());
        };

        let mut wrong_event = event_id;
        wrong_event[flip_pos] ^= flip_mask;
        let mut wrong_graph = graph_id;
        wrong_graph[flip_pos] ^= flip_mask;
        let mut wrong_vk = vk;
        wrong_vk[flip_pos] ^= flip_mask;

        // 1. Even with wrong event_id, a valid envelope still claims the join,
        // and EventIdMismatch takes precedence over object/signer mismatches.
        prop_assert!(is_joined_record(&wrong_event, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event, &wrong_vk, &wrong_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // 2. ObjectMismatch takes precedence over SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // 3. SignerMismatch fires when event_id, body, and object_id are valid.
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &graph_id, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );

        // 4. Bit-flipping canonical envelope bytes and recomputing event_id
        // must be refused as BodyNotEnvelope or BodyNotValidRecord.
        prop_assume!(!bytes.is_empty());
        let mut mutated = bytes;
        let idx = body_flip_idx % mutated.len();
        mutated[idx] ^= flip_mask;
        let mutated_id = *blake3::hash(&mutated).as_bytes();
        let outcome = check_join(&mutated_id, &vk, &graph_id, &mutated);
        prop_assert!(
            matches!(
                outcome,
                Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
            ),
            "mutated envelope must not pass check_join: got {outcome:?}"
        );
    }
}
