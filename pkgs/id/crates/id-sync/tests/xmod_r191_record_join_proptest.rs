//! Property-based tests for [`id_sync::federation::record_join`] (`Refs #29141`, `Refs #12279`).
//!
//! Covers joined-record detection (`is_joined_record`) and full D14 join
//! admission invariants (`check_join`, `JoinRefusal`).

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record_bytes(
    key_seed: [u8; 32],
    graph: [u8; 32],
    subject: &str,
    predicate: &str,
    object: &str,
) -> Result<(Vec<u8>, [u8; 32], [u8; 32]), TestCaseError> {
    let key = SigningKey::from_bytes(&key_seed);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, subject.as_bytes().to_vec()),
            Term::typed(2, predicate.as_bytes().to_vec()),
            Term::typed(3, object.as_bytes().to_vec()),
        )],
    );
    let signed = record
        .sign("namespace/proptest", "alice", &key)
        .map_err(|err| TestCaseError::fail(format!("record sign failed: {err:#}")))?;
    let bytes = signed
        .envelope
        .canonical_bytes()
        .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err:#}")))?;
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk = key.verifying_key().to_bytes();
    Ok((bytes, event_id, vk))
}

fn flip_bit(mut arr: [u8; 32], bit_idx: usize) -> [u8; 32] {
    let byte_idx = (bit_idx / 8) % 32;
    let bit_mask = 1u8 << (bit_idx % 8);
    arr[byte_idx] ^= bit_mask;
    arr
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn valid_signed_record_claims_join_and_passes_check_join(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        subject in "[a-z0-9:_-]{1,24}",
        predicate in "[a-z0-9:_-]{1,24}",
        object in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_seed, graph, &subject, &predicate, &object)?;

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph, &bytes), Ok(()));
    }

    #[test]
    fn corrupted_event_id_still_claims_join_and_refuses_event_id_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        bit_idx in 0usize..256usize,
        payload in "[a-z0-9]{1,24}",
    ) {
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_seed, graph, "urn:s", "p", &payload)?;
        let bad_event_id = flip_bit(event_id, bit_idx);

        prop_assert!(is_joined_record(&bad_event_id, &bytes));
        prop_assert_eq!(
            check_join(&bad_event_id, &vk, &graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn mismatched_object_id_refuses_object_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        bit_idx in 0usize..256usize,
        payload in "[a-z0-9]{1,24}",
    ) {
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_seed, graph, "urn:s", "p", &payload)?;
        let bad_graph = flip_bit(graph, bit_idx);

        prop_assert_eq!(
            check_join(&event_id, &vk, &bad_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }

    #[test]
    fn mismatched_signer_key_refuses_signer_mismatch(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        bit_idx in 0usize..256usize,
        payload in "[a-z0-9]{1,24}",
    ) {
        let (bytes, event_id, vk) =
            build_signed_record_bytes(key_seed, graph, "urn:s", "p", &payload)?;
        let bad_vk = flip_bit(vk, bit_idx);

        prop_assert_eq!(
            check_join(&event_id, &bad_vk, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn tampered_envelope_with_recomputed_digest_is_refused(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        byte_pos in any::<usize>(),
        xor_mask in 1u8..=255u8,
        payload in "[a-z0-9]{1,24}",
    ) {
        let (mut bytes, _, vk) =
            build_signed_record_bytes(key_seed, graph, "urn:s", "p", &payload)?;
        prop_assume!(!bytes.is_empty());
        let idx = byte_pos % bytes.len();
        bytes[idx] ^= xor_mask;
        let recomputed_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&recomputed_id, &bytes));
        let res = check_join(&recomputed_id, &vk, &graph, &bytes);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord | JoinRefusal::EventIdMismatch)
        ));
    }

    #[test]
    fn non_envelope_body_claims_join_only_under_its_own_digest(
        suffix in prop::collection::vec(any::<u8>(), 0..64),
        vk in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        bit_idx in 0usize..256usize,
    ) {
        let mut body = b"plain-non-envelope-payload:".to_vec();
        body.extend_from_slice(&suffix);
        let own_digest = *blake3::hash(&body).as_bytes();
        let other_id = flip_bit(own_digest, bit_idx);

        prop_assert!(is_joined_record(&own_digest, &body));
        prop_assert!(!is_joined_record(&other_id, &body));
        prop_assert_eq!(
            check_join(&own_digest, &vk, &graph, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );
    }
}
