//! Property-based tests auditing `id_sync::federation::record_join`
//! (`is_joined_record`, `check_join`, and `JoinRefusal` precedence across
//! valid signed records, event-id/object-id/signer mismatches, and mutated
//! envelope bytes; #12279, #12232 slice 3).
//!
//! Producer telemetry:
//! - Model: `Gemini` (runtime exposes generic name `Gemini`)
//! - Timestamp (UTC): `2027-01-01T13:46:10Z`
//! - Timestamp (America/Chicago): `2027-01-01T07:46:10-06:00`
//! - Seed: `a0c477f0ef7814cf` (Rank `#1` of 59 non-actively-claimed,
//!   `pkgs/id/crates/id-sync/src/federation/record_join.rs`)
//! - Refs: `#12279`, `#12232`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

fn build_signed_record(
    key_bytes: [u8; 32],
    graph_bytes: [u8; 32],
    subject: &[u8],
    predicate: &[u8],
    object: &[u8],
) -> ([u8; 32], [u8; 32], [u8; 32], Vec<u8>) {
    let key = SigningKey::from_bytes(&key_bytes);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph_bytes),
        vec![Triple::new(
            Term::typed(1, subject.to_vec()),
            Term::typed(2, predicate.to_vec()),
            Term::typed(3, object.to_vec()),
        )],
    );
    let signed = record
        .sign("namespace/notes", "alice", &key)
        .expect("signing valid graph record succeeds");
    let body = signed
        .envelope
        .canonical_bytes()
        .expect("canonical bytes encoding succeeds");
    let event_id = *blake3::hash(&body).as_bytes();
    let vk = key.verifying_key().to_bytes();
    (event_id, vk, graph_bytes, body)
}

proptest! {
    #[test]
    fn valid_joined_record_always_passes_claim_and_check(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        subject in prop::collection::vec(any::<u8>(), 1..=32),
        predicate in prop::collection::vec(any::<u8>(), 1..=32),
        object in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let (event_id, vk, graph, body) =
            build_signed_record(key_bytes, graph_bytes, &subject, &predicate, &object);
        prop_assert!(is_joined_record(&event_id, &body));
        prop_assert_eq!(check_join(&event_id, &vk, &graph, &body), Ok(()));
    }

    #[test]
    fn mismatch_refusals_follow_strict_event_then_object_then_signer_precedence(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        wrong_event in any::<[u8; 32]>(),
        wrong_graph in any::<[u8; 32]>(),
        wrong_vk in any::<[u8; 32]>(),
    ) {
        let (event_id, vk, graph, body) =
            build_signed_record(key_bytes, graph_bytes, b"urn:note:1", b"body", b"hi");
        prop_assume!(wrong_event != event_id);
        prop_assume!(wrong_graph != graph);
        prop_assume!(wrong_vk != vk);

        // Even with wrong event_id, an envelope-shaped body still claims the join.
        prop_assert!(is_joined_record(&wrong_event, &body));

        // EventIdMismatch takes precedence over ObjectMismatch and SignerMismatch.
        prop_assert_eq!(
            check_join(&wrong_event, &wrong_vk, &wrong_graph, &body),
            Err(JoinRefusal::EventIdMismatch)
        );

        // ObjectMismatch takes precedence over SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &wrong_graph, &body),
            Err(JoinRefusal::ObjectMismatch)
        );

        // SignerMismatch fires when event_id and object_id both match.
        prop_assert_eq!(
            check_join(&event_id, &wrong_vk, &graph, &body),
            Err(JoinRefusal::SignerMismatch)
        );
    }

    #[test]
    fn single_bit_flip_with_recomputed_digest_never_passes(
        key_bytes in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        flip_idx_raw in any::<usize>(),
        flip_bit in 0u8..8u8,
    ) {
        let (_event_id, vk, graph, mut body) =
            build_signed_record(key_bytes, graph_bytes, b"urn:note:2", b"p", b"payload");
        let idx = flip_idx_raw % body.len();
        body[idx] ^= 1u8 << flip_bit;
        let mutated_event_id = *blake3::hash(&body).as_bytes();

        prop_assert!(is_joined_record(&mutated_event_id, &body));
        let res = check_join(&mutated_event_id, &vk, &graph, &body);
        prop_assert!(res.is_err());
    }

    #[test]
    fn digest_matched_non_envelope_bytes_are_claimed_and_refused_as_not_envelope(
        raw in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        // Avoid accidental valid envelopes (virtually impossible for <=32 bytes).
        if id_core::signed_envelope::Envelope::decode(&raw).is_ok() {
            return Ok(());
        }
        let digest = *blake3::hash(&raw).as_bytes();
        prop_assert!(is_joined_record(&digest, &raw));
        prop_assert_eq!(
            check_join(&digest, &[0u8; 32], &[0u8; 32], &raw),
            Err(JoinRefusal::BodyNotEnvelope)
        );
    }
}

#[test]
fn join_refusal_variants_are_distinct_copy_and_debug() {
    let variants = [
        JoinRefusal::BodyNotEnvelope,
        JoinRefusal::BodyNotValidRecord,
        JoinRefusal::EventIdMismatch,
        JoinRefusal::ObjectMismatch,
        JoinRefusal::SignerMismatch,
    ];
    for (i, a) in variants.iter().enumerate() {
        let copied = *a;
        assert_eq!(copied, *a);
        assert!(!format!("{copied:?}").is_empty());
        for (j, b) in variants.iter().enumerate() {
            assert_eq!(i == j, a == b);
        }
    }
}
