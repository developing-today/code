//! Property-based audit suite for `id_sync::federation::record_join`
//! (`Refs #12279`, `Refs #12232`, `Refs #4406`).
//!
//! Covers:
//! 1. Valid signed `GraphRecord` canonical envelopes claiming the D14 join
//!    (`is_joined_record`) and passing `check_join` idempotently.
//! 2. Strict `JoinRefusal` precedence ordering:
//!    `EventIdMismatch` > `BodyNotEnvelope` > `BodyNotValidRecord` >
//!    `ObjectMismatch` > `SignerMismatch`.
//! 3. Tampered Ed25519 signature bytes inside a decodable `RecordEnvelope`
//!    refusing with `JoinRefusal::BodyNotValidRecord` even when `object_id`
//!    and `verifying_key` also mismatch.
//! 4. Single-byte mutations and truncations of canonical envelope bytes never
//!    passing `check_join`, even with a recomputed BLAKE3 `event_id`.
//! 5. Non-envelope payloads (including empty bytes) claiming the join if and
//!    only if addressed by their own BLAKE3 digest, and refusing with
//!    `JoinRefusal::BodyNotEnvelope` vs `JoinRefusal::EventIdMismatch`.
//! 6. Exact parity between `id_sync::federation::record_join` and its
//!    `id_sync::federation::slices::record_join` re-export, plus lossless
//!    `WireJoinRefusal` round-trip bijection across all five refusal classes.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::{Envelope as RecordEnvelope, LogicalGraphId};
use id_sync::federation::exchange_net::WireJoinRefusal;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::slices::record_join as slices_record_join;
use proptest::prelude::*;

type SignedRecordTuple = (RecordEnvelope, Vec<u8>, [u8; 32], [u8; 32]);

fn sign_graph_record(
    key_bytes: [u8; 32],
    graph_bytes: [u8; 32],
    namespace: &str,
    author: &str,
    triples: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)>,
) -> Result<SignedRecordTuple, TestCaseError> {
    let key = SigningKey::from_bytes(&key_bytes);
    let vk = key.verifying_key().to_bytes();
    let converted = triples
        .into_iter()
        .map(|(s, p, o)| Triple::new(Term::typed(1, s), Term::typed(2, p), Term::typed(3, o)))
        .collect();
    let record = GraphRecord::new(LogicalGraphId::new(graph_bytes), converted);
    let signed = record
        .sign(namespace, author, &key)
        .map_err(|err| TestCaseError::fail(format!("GraphRecord::sign failed: {err}")))?;
    let bytes = signed
        .envelope
        .canonical_bytes()
        .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err}")))?;
    let event_id = *blake3::hash(&bytes).as_bytes();
    Ok((signed.envelope, bytes, event_id, vk))
}

fn arb_triples() -> impl Strategy<Value = Vec<(Vec<u8>, Vec<u8>, Vec<u8>)>> {
    prop::collection::vec(
        (
            prop::collection::vec(any::<u8>(), 1..=24),
            prop::collection::vec(any::<u8>(), 1..=24),
            prop::collection::vec(any::<u8>(), 0..=48),
        ),
        1..=4,
    )
}

fn xor_byte_at(mut arr: [u8; 32], idx: usize, mask: u8) -> [u8; 32] {
    if let Some(slot) = arr.get_mut(idx % 32) {
        *slot ^= mask;
    }
    arr
}

proptest! {
    #[test]
    fn valid_signed_record_claims_join_and_passes_check_join(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        namespace in "[a-z0-9/_-]{1,24}",
        author in "[a-z0-9_-]{1,24}",
        triples in arb_triples(),
    ) {
        let (_env, bytes, event_id, vk) =
            sign_graph_record(key_bytes, graph_bytes, &namespace, &author, triples)?;

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_bytes, &bytes), Ok(()));
        // Admission check is pure and idempotent across repeated invocations.
        prop_assert_eq!(check_join(&event_id, &vk, &graph_bytes, &bytes), Ok(()));
    }

    #[test]
    fn check_join_refusal_precedence_is_strictly_ordered(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=48),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let (_env, bytes, event_id, vk) = sign_graph_record(
            key_bytes,
            graph_bytes,
            "namespace/audit-103548",
            "auditor",
            vec![(b"urn:audit:subj".to_vec(), b"urn:audit:pred".to_vec(), payload)],
        )?;

        let wrong_event_id = xor_byte_at(event_id, flip_idx, flip_mask);
        let wrong_graph = xor_byte_at(graph_bytes, flip_idx, flip_mask);
        let wrong_vk = xor_byte_at(vk, flip_idx, flip_mask);

        // Even with a mismatched event_id, a valid RecordEnvelope still claims the join.
        prop_assert!(is_joined_record(&wrong_event_id, &bytes));

        // Precedence 1: EventIdMismatch beats ObjectMismatch and SignerMismatch.
        prop_assert_eq!(
            check_join(&wrong_event_id, &wrong_vk, &wrong_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Precedence 2: ObjectMismatch beats SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        // Precedence 3: SignerMismatch when event_id and object_id both match.
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &graph_bytes, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn tampered_signature_refuses_with_body_not_valid_record(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=32),
        sig_idx in 0_usize..64,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let (mut forged_env, _bytes, _event_id, vk) = sign_graph_record(
            key_bytes,
            graph_bytes,
            "namespace/audit-103548",
            "auditor",
            vec![(b"urn:audit:sig".to_vec(), b"body".to_vec(), payload)],
        )?;

        if let Some(sig_byte) = forged_env.signature.get_mut(sig_idx) {
            *sig_byte ^= flip_mask;
        }
        let forged_bytes = forged_env
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("forged canonical_bytes failed: {err}")))?;
        let forged_event_id = *blake3::hash(&forged_bytes).as_bytes();
        let wrong_graph = xor_byte_at(graph_bytes, 0, 0xFF);
        let wrong_vk = xor_byte_at(vk, 0, 0xFF);

        prop_assert!(is_joined_record(&forged_event_id, &forged_bytes));
        prop_assert_eq!(
            check_join(&forged_event_id, &vk, &graph_bytes, &forged_bytes),
            Err(JoinRefusal::BodyNotValidRecord)
        );
        // BodyNotValidRecord precedes ObjectMismatch and SignerMismatch.
        prop_assert_eq!(
            check_join(&forged_event_id, &wrong_vk, &wrong_graph, &forged_bytes),
            Err(JoinRefusal::BodyNotValidRecord)
        );
    }

    #[test]
    fn byte_mutation_and_truncation_never_pass_check_join(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        raw_idx in any::<usize>(),
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let (_env, bytes, _event_id, vk) = sign_graph_record(
            key_bytes,
            graph_bytes,
            "namespace/audit-103548",
            "auditor",
            vec![(b"urn:audit:mut".to_vec(), b"body".to_vec(), payload)],
        )?;
        prop_assume!(!bytes.is_empty());

        let mut mutated = bytes.clone();
        let idx = raw_idx % mutated.len();
        if let Some(slot) = mutated.get_mut(idx) {
            *slot ^= flip_mask;
        }
        let mutated_id = *blake3::hash(&mutated).as_bytes();
        prop_assert!(is_joined_record(&mutated_id, &mutated));
        let mut_res = check_join(&mutated_id, &vk, &graph_bytes, &mutated);
        prop_assert!(
            matches!(
                mut_res,
                Err(JoinRefusal::BodyNotEnvelope
                    | JoinRefusal::BodyNotValidRecord
                    | JoinRefusal::EventIdMismatch
                    | JoinRefusal::ObjectMismatch
                    | JoinRefusal::SignerMismatch)
            ),
            "mutated canonical bytes must not pass check_join: got {mut_res:?}"
        );

        let cut = raw_idx % bytes.len();
        if let Some(truncated) = bytes.get(..cut) {
            let trunc_id = *blake3::hash(truncated).as_bytes();
            prop_assert!(is_joined_record(&trunc_id, truncated));
            let trunc_res = check_join(&trunc_id, &vk, &graph_bytes, truncated);
            prop_assert!(
                matches!(
                    trunc_res,
                    Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
                ),
                "truncated canonical bytes must not pass check_join: got {trunc_res:?}"
            );
        }
    }

    #[test]
    fn non_envelope_bytes_classify_cleanly_by_blake3_digest(
        body in prop::collection::vec(any::<u8>(), 0..=128),
        vk in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        prop_assume!(RecordEnvelope::decode(&body).is_err());

        let digest = *blake3::hash(&body).as_bytes();
        let unrelated = xor_byte_at(digest, flip_idx, flip_mask);

        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &vk, &object_id, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        prop_assert!(!is_joined_record(&unrelated, &body));
        prop_assert_eq!(
            check_join(&unrelated, &vk, &object_id, &body),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn slices_reexport_matches_parent_module_on_arbitrary_inputs(
        event_id in any::<[u8; 32]>(),
        vk in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 0..=96),
    ) {
        prop_assert_eq!(
            is_joined_record(&event_id, &body),
            slices_record_join::is_joined_record(&event_id, &body)
        );
        prop_assert_eq!(
            check_join(&event_id, &vk, &object_id, &body),
            slices_record_join::check_join(&event_id, &vk, &object_id, &body)
        );
    }
}

#[test]
fn empty_body_and_wire_join_refusal_bijection() {
    let empty_digest = *blake3::hash(b"").as_bytes();
    let other_id = xor_byte_at(empty_digest, 0, 0x01);
    assert!(is_joined_record(&empty_digest, b""));
    assert!(!is_joined_record(&other_id, b""));
    assert_eq!(
        check_join(&empty_digest, &[0_u8; 32], &[0_u8; 32], b""),
        Err(JoinRefusal::BodyNotEnvelope)
    );
    assert_eq!(
        check_join(&other_id, &[0_u8; 32], &[0_u8; 32], b""),
        Err(JoinRefusal::EventIdMismatch)
    );

    let all_refusals = [
        JoinRefusal::BodyNotEnvelope,
        JoinRefusal::BodyNotValidRecord,
        JoinRefusal::EventIdMismatch,
        JoinRefusal::ObjectMismatch,
        JoinRefusal::SignerMismatch,
    ];
    for refusal in all_refusals {
        let wire = WireJoinRefusal::from(&refusal);
        let round_trip = JoinRefusal::from(wire);
        assert_eq!(round_trip, refusal);
        assert!(!format!("{refusal:?}").is_empty());
    }
}
