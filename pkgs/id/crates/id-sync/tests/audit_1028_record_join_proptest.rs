//! Property-based tests for `id_sync::federation::record_join` (#4406, #25105).
//!
//! Covers the D14 admission check (`is_joined_record` and `check_join`):
//! valid signed record admission, event-ID mismatch, logical-graph object
//! mismatch, verifying-key signer mismatch, non-envelope digest claims,
//! and tamper resistance when event IDs are recomputed over corrupted bytes.

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn arb_ascii_ident() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..=16)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn arb_signed_record() -> impl Strategy<Value = ([u8; 32], [u8; 32], [u8; 32], Vec<u8>)> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        arb_ascii_ident(),
        arb_ascii_ident(),
        prop::collection::vec(any::<u8>(), 1..=24),
        prop::collection::vec(any::<u8>(), 1..=24),
        prop::collection::vec(any::<u8>(), 1..=32),
    )
        .prop_filter_map(
            "valid signed record canonical bytes",
            |(seed, graph, ns, author, subj, pred, obj)| {
                let key = SigningKey::from_bytes(&seed);
                let verifying_key = key.verifying_key().to_bytes();
                let record = GraphRecord::new(
                    LogicalGraphId::new(graph),
                    vec![Triple::new(
                        Term::typed(1, subj),
                        Term::typed(2, pred),
                        Term::typed(3, obj),
                    )],
                );
                let signed = record
                    .sign(&format!("namespace/{ns}"), &author, &key)
                    .ok()?;
                let bytes = signed.envelope.canonical_bytes().ok()?;
                let event_id = *blake3::hash(&bytes).as_bytes();
                Some((event_id, verifying_key, graph, bytes))
            },
        )
}

proptest! {
    #[test]
    fn valid_signed_record_passes_join_admission(
        (event_id, verifying_key, graph, bytes) in arb_signed_record()
    ) {
        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &verifying_key, &graph, &bytes), Ok(()));
    }

    #[test]
    fn event_id_mismatch_is_refused_while_envelope_claims_join(
        (event_id, verifying_key, graph, bytes) in arb_signed_record(),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let mut wrong_event = event_id;
        wrong_event[flip_idx] ^= flip_mask;
        prop_assert_ne!(wrong_event, event_id);
        prop_assert!(is_joined_record(&wrong_event, &bytes));
        prop_assert_eq!(
            check_join(&wrong_event, &verifying_key, &graph, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
    }

    #[test]
    fn object_mismatch_is_refused_when_graph_id_differs(
        (event_id, verifying_key, graph, bytes) in arb_signed_record(),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let mut wrong_graph = graph;
        wrong_graph[flip_idx] ^= flip_mask;
        prop_assert_ne!(wrong_graph, graph);
        prop_assert_eq!(
            check_join(&event_id, &verifying_key, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
    }

    #[test]
    fn signer_mismatch_is_refused_when_verifying_key_differs(
        (event_id, verifying_key, graph, bytes) in arb_signed_record(),
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let mut wrong_key = verifying_key;
        wrong_key[flip_idx] ^= flip_mask;
        prop_assert_ne!(wrong_key, verifying_key);
        prop_assert_eq!(
            check_join(&event_id, &wrong_key, &graph, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn non_envelope_digest_claim_is_refused_and_unrelated_event_claims_nothing(
        suffix in prop::collection::vec(b'a'..=b'z', 0..=32),
        verifying_key in any::<[u8; 32]>(),
        graph in any::<[u8; 32]>(),
        flip_idx in 0_usize..32,
    ) {
        let mut body = b"not an envelope ".to_vec();
        body.extend_from_slice(&suffix);
        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));
        prop_assert_eq!(
            check_join(&digest, &verifying_key, &graph, &body),
            Err(JoinRefusal::BodyNotEnvelope)
        );

        let mut unrelated_event = digest;
        unrelated_event[flip_idx] ^= 0xff;
        prop_assert!(!is_joined_record(&unrelated_event, &body));
    }

    #[test]
    fn tampered_envelope_body_with_recomputed_event_id_is_refused(
        (_, verifying_key, graph, mut bytes) in arb_signed_record(),
        pos_seed in any::<usize>(),
        flip_mask in 1_u8..=u8::MAX,
    ) {
        prop_assume!(!bytes.is_empty());
        let idx = pos_seed % bytes.len();
        bytes[idx] ^= flip_mask;
        let recomputed_event = *blake3::hash(&bytes).as_bytes();
        prop_assert!(is_joined_record(&recomputed_event, &bytes));
        prop_assert!(check_join(&recomputed_event, &verifying_key, &graph, &bytes).is_err());
    }
}
