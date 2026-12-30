//! Property-based audit tests for `id_sync::federation::record_join` (Run 206).
//!
//! Covers valid joined-record admission, all five `JoinRefusal` error classes,
//! refusal precedence ordering, signature-bit tampering with recomputed event IDs,
//! and non-claiming version detection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record(
    key_seed: [u8; 32],
    graph: [u8; 32],
    namespace: &str,
    signer: &str,
    subject: &[u8],
    predicate: &[u8],
    object: &[u8],
) -> (SigningKey, Vec<u8>, [u8; 32]) {
    let key = SigningKey::from_bytes(&key_seed);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, subject.to_vec()),
            Term::typed(2, predicate.to_vec()),
            Term::typed(3, object.to_vec()),
        )],
    );
    let signed = record
        .sign(namespace, signer, &key)
        .expect("signing valid graph record");
    let bytes = signed
        .envelope
        .canonical_bytes()
        .expect("canonical envelope bytes");
    let event_id = *blake3::hash(&bytes).as_bytes();
    (key, bytes, event_id)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_joined_record_is_claimed_and_admitted(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        namespace in "[a-z0-9/_-]{1,24}",
        signer in "[a-z0-9_-]{1,20}",
        subj in prop::collection::vec(any::<u8>(), 1..=24),
        pred in prop::collection::vec(any::<u8>(), 1..=24),
        obj in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let (key, bytes, event_id) =
            build_signed_record(key_seed, graph, &namespace, &signer, &subj, &pred, &obj);
        let vk = key.verifying_key().to_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph, &bytes), Ok(()));
    }

    #[test]
    fn mismatched_event_id_object_and_signer_refuse_in_precedence_order(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        other_graph in any::<[u8; 32]>(),
        event_xor in 1_u8..=255_u8,
    ) {
        prop_assume!(key_seed != other_seed);
        prop_assume!(graph != other_graph);

        let (key, bytes, event_id) =
            build_signed_record(key_seed, graph, "ns/test", "alice", b"s", b"p", b"o");
        let vk = key.verifying_key().to_bytes();
        let other_vk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        prop_assume!(vk != other_vk);

        let mut bad_event_id = event_id;
        bad_event_id[0] ^= event_xor;

        // Envelope body still claims the join even under the wrong event ID.
        prop_assert!(is_joined_record(&bad_event_id, &bytes));

        // 1. EventIdMismatch takes precedence over ObjectMismatch and SignerMismatch.
        prop_assert_eq!(
            check_join(&bad_event_id, &other_vk, &other_graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
        // 2. ObjectMismatch takes precedence over SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &other_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
        // 3. SignerMismatch fires when event_id and object_id match.
        prop_assert_eq!(
            check_join(&event_id, &other_vk, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn tampered_signature_with_recomputed_event_id_returns_body_not_valid_record(
        key_seed in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        sig_byte_idx in 0_usize..64_usize,
        flip_mask in 1_u8..=255_u8,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let record = GraphRecord::new(
            LogicalGraphId::new(graph),
            vec![Triple::new(
                Term::typed(1, b"urn:item:1".to_vec()),
                Term::typed(2, b"kind".to_vec()),
                Term::typed(3, b"note".to_vec()),
            )],
        );
        let signed = record.sign("ns/tamper", "bob", &key).expect("sign");
        let mut forged = signed.envelope;
        forged.signature[sig_byte_idx] ^= flip_mask;
        let forged_bytes = forged.canonical_bytes().expect("encode forged");
        let forged_event_id = *blake3::hash(&forged_bytes).as_bytes();
        let vk = key.verifying_key().to_bytes();

        prop_assert!(is_joined_record(&forged_event_id, &forged_bytes));
        prop_assert_eq!(
            check_join(&forged_event_id, &vk, &graph, &forged_bytes),
            Err(JoinRefusal::BodyNotValidRecord)
        );
    }

    #[test]
    fn non_envelope_body_addressed_by_digest_returns_body_not_envelope(
        prefix in "[a-zA-Z0-9 ]{1,48}",
        vk in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
    ) {
        // Plain ASCII text is not a CBOR RecordEnvelope.
        let body = format!("plain-text-not-cbor:{prefix}").into_bytes();
        let digest = *blake3::hash(&body).as_bytes();

        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &vk, &graph, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        let mut unrelated_id = digest;
        unrelated_id[0] ^= 0xFF;
        prop_assert!(!is_joined_record(&unrelated_id, &body));
    }
}
