//! Property-based tests for `id_sync::federation::record_join`.
//!
//! Run 212 (`id-sync-audit-003146-record-join-v1`)
//! Refs #12279 #12232

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::{Envelope as RecordEnvelope, LogicalGraphId};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record_bytes(
    key_bytes: [u8; 32],
    graph_bytes: [u8; 32],
    payload: Vec<u8>,
) -> Result<(Vec<u8>, [u8; 32], [u8; 32]), TestCaseError> {
    let key = SigningKey::from_bytes(&key_bytes);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_bytes),
        vec![Triple::new(
            Term::typed(1, b"urn:audit:subj".to_vec()),
            Term::typed(2, b"urn:audit:pred".to_vec()),
            Term::typed(3, payload),
        )],
    );
    let Ok(signed) = record.sign("namespace/audit", "auditor", &key) else {
        return Err(TestCaseError::fail("signing GraphRecord failed"));
    };
    let Ok(bytes) = signed.envelope.canonical_bytes() else {
        return Err(TestCaseError::fail(
            "encoding canonical envelope bytes failed",
        ));
    };
    let event_id = *blake3::hash(&bytes).as_bytes();
    let verifying_key = key.verifying_key().to_bytes();
    Ok((bytes, event_id, verifying_key))
}

proptest! {
    #[test]
    fn valid_joined_record_is_claimed_and_admitted(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let (bytes, event_id, vk) = build_signed_record_bytes(key_bytes, graph_bytes, payload)?;
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_bytes, &bytes), Ok(()));
    }

    #[test]
    fn wrong_event_id_still_claims_join_and_fails_with_event_id_mismatch(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        wrong_event in any::<[u8; 32]>(),
        wrong_vk in any::<[u8; 32]>(),
        wrong_obj in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let (bytes, event_id, _vk) = build_signed_record_bytes(key_bytes, graph_bytes, payload)?;
        prop_assume!(wrong_event != event_id);

        // Even with a mismatched event_id, the decodable envelope claims the join.
        prop_assert!(is_joined_record(&wrong_event, &bytes));
        // EventIdMismatch takes precedence over ObjectMismatch and SignerMismatch.
        prop_assert_eq!(
            check_join(&wrong_event, &wrong_vk, &wrong_obj, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn wrong_object_id_fails_with_object_mismatch_before_signer_mismatch(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        wrong_obj in any::<[u8; 32]>(),
        any_vk in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        prop_assume!(wrong_obj != graph_bytes);
        let (bytes, event_id, _vk) = build_signed_record_bytes(key_bytes, graph_bytes, payload)?;
        prop_assert_eq!(
            check_join(&event_id, &any_vk, &wrong_obj, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }

    #[test]
    fn wrong_verifying_key_fails_with_signer_mismatch(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        wrong_vk in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let (bytes, event_id, vk) = build_signed_record_bytes(key_bytes, graph_bytes, payload)?;
        prop_assume!(wrong_vk != vk);
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &graph_bytes, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn tampered_envelope_body_with_recomputed_digest_is_refused(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        flip_idx in any::<usize>(),
        flip_mask in 1u8..=255u8,
    ) {
        let (mut bytes, _event_id, vk) = build_signed_record_bytes(key_bytes, graph_bytes, payload)?;
        prop_assume!(!bytes.is_empty());
        let idx = flip_idx % bytes.len();
        bytes[idx] ^= flip_mask;
        let recomputed_event = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&recomputed_event, &bytes));
        let res = check_join(&recomputed_event, &vk, &graph_bytes, &bytes);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));
    }

    #[test]
    fn arbitrary_non_envelope_bytes_respect_content_address_claim_boundary(
        body in prop::collection::vec(any::<u8>(), 0..=96),
        other_event in any::<[u8; 32]>(),
        vk in any::<[u8; 32]>(),
        obj in any::<[u8; 32]>(),
    ) {
        prop_assume!(RecordEnvelope::decode(&body).is_err());
        let digest = *blake3::hash(&body).as_bytes();

        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &vk, &obj, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        prop_assume!(other_event != digest);
        prop_assert!(!is_joined_record(&other_event, &body));
        prop_assert_eq!(
            check_join(&other_event, &vk, &obj, &body),
            Err(JoinRefusal::EventIdMismatch)
        );
    }
}
