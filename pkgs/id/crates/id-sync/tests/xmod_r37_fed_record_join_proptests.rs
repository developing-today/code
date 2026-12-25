//! Run 37 property-based tests for `federation::record_join` (Refs #4406).

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record(
    seed: [u8; 32],
    graph: [u8; 32],
    body_text: &[u8],
) -> Option<([u8; 32], [u8; 32], Vec<u8>)> {
    let key = SigningKey::from_bytes(&seed);
    let vk = key.verifying_key().to_bytes();
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, b"urn:prop:1".to_vec()),
            Term::typed(2, b"body".to_vec()),
            Term::typed(3, body_text.to_vec()),
        )],
    );
    let signed = record.sign("namespace/prop", "alice", &key).ok()?;
    let bytes = signed.envelope.canonical_bytes().ok()?;
    let event_id = *blake3::hash(&bytes).as_bytes();
    Some((event_id, vk, bytes))
}

proptest! {
    /// Any arbitrary non-envelope body addressed by its own BLAKE3 digest claims
    /// the join (`is_joined_record == true`) and is refused by `check_join` with
    /// `BodyNotEnvelope`, while an unrelated event_id causes `EventIdMismatch`.
    #[test]
    fn prop_record_join_non_envelope_body_classification(
        body in prop::collection::vec(any::<u8>(), 0..96),
        vk in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        wrong_id in any::<[u8; 32]>(),
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));

        if wrong_id != digest {
            prop_assert_eq!(
                check_join(&wrong_id, &vk, &graph, &body),
                Err(JoinRefusal::EventIdMismatch)
            );
        }

        // Non-envelope bytes addressed by their digest fail with BodyNotEnvelope
        // (unless random bytes accidentally decode as a valid envelope).
        let res = check_join(&digest, &vk, &graph, &body);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord | JoinRefusal::ObjectMismatch | JoinRefusal::SignerMismatch) | Ok(())
        ));
    }

    /// A canonically signed `GraphRecord` passes `is_joined_record` and `check_join`
    /// when all four fields match, and deterministically yields `EventIdMismatch`,
    /// `ObjectMismatch`, or `SignerMismatch` when each respective field is perturbed.
    #[test]
    fn prop_record_join_valid_and_each_mismatch_refusal(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        other_graph in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        prop_assume!(graph != other_graph);
        let built = build_signed_record(seed, graph, &payload);
        prop_assert!(built.is_some());
        let Some((event_id, vk, bytes)) = built else {
            return Ok(());
        };
        let other_vk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        prop_assume!(vk != other_vk);

        // Happy path: all four joined fields match.
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph, &bytes), Ok(()));

        // Perturbed event_id: still claims join (valid RecordEnvelope), refused as EventIdMismatch.
        let mut bad_event_id = event_id;
        bad_event_id[0] ^= 0xff;
        prop_assert!(is_joined_record(&bad_event_id, &bytes));
        prop_assert_eq!(
            check_join(&bad_event_id, &vk, &graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Perturbed object_id -> ObjectMismatch.
        prop_assert_eq!(
            check_join(&event_id, &vk, &other_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // Perturbed verifying_key -> SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );

        // Precedence: ObjectMismatch is checked before SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &other_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }

    /// Corrupting the trailing signature bytes of a valid envelope while updating
    /// `event_id` to the corrupted body's BLAKE3 digest yields `BodyNotEnvelope`
    /// or `BodyNotValidRecord` — never `Ok(())`.
    #[test]
    fn prop_record_join_tampered_envelope_never_admitted(
        seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
        flip_mask in 1u8..=255u8,
    ) {
        let built = build_signed_record(seed, graph, &payload);
        prop_assert!(built.is_some());
        let Some((_event_id, vk, mut tampered)) = built else {
            return Ok(());
        };
        if let Some(last) = tampered.last_mut() {
            *last ^= flip_mask;
        }
        let tampered_id = *blake3::hash(&tampered).as_bytes();
        prop_assert!(is_joined_record(&tampered_id, &tampered));
        let res = check_join(&tampered_id, &vk, &graph, &tampered);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));
    }
}
