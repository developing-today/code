//! Defensive offline-replay and adversarial admission tests for
//! [`id_sync::federation::record_join`].
//!
//! Covers valid joined-record admission, non-carrier passthrough detection,
//! every [`JoinRefusal`] failure class (`EventIdMismatch`, `BodyNotEnvelope`,
//! `BodyNotValidRecord`, `ObjectMismatch`, `SignerMismatch`), and strict
//! refusal precedence when multiple join fields are forged simultaneously
//! (Refs #12279, Refs #12232).

use ed25519_dalek::SigningKey;
use id_core::graph::record::{GraphRecord, OpenedRecord};
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};

const GRAPH_A: [u8; 32] = [0x11; 32];
const GRAPH_B: [u8; 32] = [0x22; 32];

fn make_signed(
    key_bytes: [u8; 32],
    graph: [u8; 32],
) -> Result<(SigningKey, OpenedRecord, Vec<u8>), String> {
    let key = SigningKey::from_bytes(&key_bytes);
    let record = GraphRecord::new(
        LogicalGraphId::new(graph),
        vec![Triple::new(
            Term::typed(1, b"urn:audit:record:1".to_vec()),
            Term::typed(2, b"urn:audit:pred".to_vec()),
            Term::typed(3, b"offline-replay-check".to_vec()),
        )],
    );
    let signed = record
        .sign("namespace/audit", "auditor", &key)
        .map_err(|err| format!("sign failed: {err:?}"))?;
    let bytes = signed
        .envelope
        .canonical_bytes()
        .map_err(|err| format!("canonical_bytes failed: {err:?}"))?;
    Ok((key, signed, bytes))
}

#[test]
fn valid_joined_record_is_detected_and_admitted_cleanly() -> Result<(), String> {
    let (key, _signed, bytes) = make_signed([0x07; 32], GRAPH_A)?;
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk = key.verifying_key().to_bytes();

    assert!(is_joined_record(&event_id, &bytes));
    assert_eq!(check_join(&event_id, &vk, &GRAPH_A, &bytes), Ok(()));
    Ok(())
}

#[test]
fn non_envelope_body_claims_join_only_when_addressed_by_own_blake3_digest() {
    let raw = b"plain-non-envelope-payload";
    let digest = *blake3::hash(raw).as_bytes();
    let unrelated = [0x99; 32];

    // Unrelated event_id + non-envelope body is left to the gate (not a join claim).
    assert!(!is_joined_record(&unrelated, raw));

    // Digest-addressed non-envelope body claims the join and fails with BodyNotEnvelope.
    assert!(is_joined_record(&digest, raw));
    assert_eq!(
        check_join(&digest, &[0x01; 32], &GRAPH_A, raw),
        Err(JoinRefusal::BodyNotEnvelope)
    );
}

#[test]
fn tampered_signature_or_payload_with_recomputed_event_id_fails_as_body_not_valid_record()
-> Result<(), String> {
    let (key, signed, _bytes) = make_signed([0x08; 32], GRAPH_A)?;
    let vk = key.verifying_key().to_bytes();

    // 1. Flip a bit in the Ed25519 signature and recompute the outer BLAKE3 event_id.
    let mut bad_sig_env = signed.envelope.clone();
    bad_sig_env.signature[0] ^= 0xFF;
    let bad_sig_bytes = bad_sig_env
        .canonical_bytes()
        .map_err(|err| format!("bad_sig canonical_bytes failed: {err:?}"))?;
    let bad_sig_event = *blake3::hash(&bad_sig_bytes).as_bytes();
    assert!(is_joined_record(&bad_sig_event, &bad_sig_bytes));
    assert_eq!(
        check_join(&bad_sig_event, &vk, &GRAPH_A, &bad_sig_bytes),
        Err(JoinRefusal::BodyNotValidRecord)
    );

    // 2. Flip a bit in the raw payload bytes and recompute the outer BLAKE3 event_id.
    let mut bad_payload_env = signed.envelope;
    if let Some(first) = bad_payload_env.payload.first_mut() {
        *first ^= 0xFF;
    }
    let bad_payload_bytes = bad_payload_env
        .canonical_bytes()
        .map_err(|err| format!("bad_payload canonical_bytes failed: {err:?}"))?;
    let bad_payload_event = *blake3::hash(&bad_payload_bytes).as_bytes();
    assert!(is_joined_record(&bad_payload_event, &bad_payload_bytes));
    assert_eq!(
        check_join(&bad_payload_event, &vk, &GRAPH_A, &bad_payload_bytes),
        Err(JoinRefusal::BodyNotValidRecord)
    );
    Ok(())
}

#[test]
fn cross_graph_replay_is_refused_as_object_mismatch_before_signer_check() -> Result<(), String> {
    let (key_a, _signed, bytes) = make_signed([0x09; 32], GRAPH_A)?;
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk_a = key_a.verifying_key().to_bytes();
    let vk_b = SigningKey::from_bytes(&[0x0A; 32])
        .verifying_key()
        .to_bytes();

    // Same signer and event_id, wrong logical graph -> ObjectMismatch.
    assert_eq!(
        check_join(&event_id, &vk_a, &GRAPH_B, &bytes),
        Err(JoinRefusal::ObjectMismatch)
    );

    // Both graph and signer wrong -> ObjectMismatch takes deterministic precedence.
    assert_eq!(
        check_join(&event_id, &vk_b, &GRAPH_B, &bytes),
        Err(JoinRefusal::ObjectMismatch)
    );
    Ok(())
}

#[test]
fn forged_verifying_key_header_is_refused_as_signer_mismatch() -> Result<(), String> {
    let (_key_a, _signed, bytes) = make_signed([0x0B; 32], GRAPH_A)?;
    let event_id = *blake3::hash(&bytes).as_bytes();
    let vk_other = SigningKey::from_bytes(&[0x0C; 32])
        .verifying_key()
        .to_bytes();

    assert!(is_joined_record(&event_id, &bytes));
    assert_eq!(
        check_join(&event_id, &vk_other, &GRAPH_A, &bytes),
        Err(JoinRefusal::SignerMismatch)
    );
    Ok(())
}

#[test]
fn event_id_mismatch_takes_strict_precedence_over_all_downstream_join_errors() -> Result<(), String>
{
    let (_key_a, _signed, bytes) = make_signed([0x0D; 32], GRAPH_A)?;
    let forged_event_id = [0xEE; 32];
    let wrong_vk = [0xFF; 32];

    // Valid envelope bytes under a forged event_id still claim the join via Envelope::decode.
    assert!(is_joined_record(&forged_event_id, &bytes));
    // Even with wrong_vk and wrong graph (GRAPH_B), EventIdMismatch is returned first.
    assert_eq!(
        check_join(&forged_event_id, &wrong_vk, &GRAPH_B, &bytes),
        Err(JoinRefusal::EventIdMismatch)
    );
    Ok(())
}
