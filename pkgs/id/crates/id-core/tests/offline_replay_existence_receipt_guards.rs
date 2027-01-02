//! ABI.md drift audit (Run 263, 2027-01-02T04:31:11Z, model: Gemini [generic]):
//! Pure Rust host-side offline-replay verification guards for `id_core::existence_receipt`.
//! Verified zero FFI exports or Roc platform ABI symbols (`roc-web-wasm`/`roc-world` ABI.md); no code drift.
//!
//! Defensive offline-replay verification guards for `id_core::existence_receipt`.
//!
//! Covers canonical encode/decode round-trip, `check_presence` challenge and
//! content binding, validity window boundaries (`NotYetValid` / `Expired`),
//! Ed25519 signature tamper detection (`BadSignature`), and refusal of
//! non-presence B19 assertion tags (`WrongAssertion`).

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::existence_receipt::{
    AckError, ExistsAck, SignedAck, TAG_ACCEPTED, TAG_RETAINED_UNTIL, TAG_VERIFIED_PRESENT,
    check_presence, presence_response, subject_digest, verify,
};

fn build_signed_ack(key: &SigningKey, content: &[u8]) -> SignedAck {
    let challenge = [0x42; 32];
    let body = ExistsAck {
        receipt_id: [0x10; 32],
        challenge,
        response: presence_response(&challenge, content),
        subject_digest: subject_digest(content),
        responder: "node-alpha".to_owned(),
        responder_key: key.verifying_key().to_bytes(),
        recipient_key: [0x99; 32],
        scope: "tenant/default".to_owned(),
        observed_at: 1_000,
        epoch: 7,
        policy_digest: [0x22; 32],
        valid_from: 1_000,
        valid_until: 2_000,
    };
    let sig = key.sign(&body.canonical_bytes()).to_bytes();
    SignedAck {
        body,
        signature: sig,
    }
}

#[test]
fn signed_ack_round_trips_and_verifies_presence_and_window_bounds() -> Result<(), AckError> {
    let key = SigningKey::from_bytes(&[0x33; 32]);
    let content = b"offline-replay-verified-payload";
    let ack = build_signed_ack(&key, content);

    let wire = ack.encode();
    let decoded = SignedAck::decode(&wire)?;
    assert_eq!(decoded, ack);

    assert!(check_presence(&decoded.body, content).is_ok());
    assert_eq!(
        check_presence(&decoded.body, b"tampered-payload"),
        Err(AckError::PresenceMismatch)
    );

    assert!(verify(&decoded, 1_000).is_ok());
    assert!(verify(&decoded, 1_999).is_ok());
    assert_eq!(verify(&decoded, 999), Err(AckError::NotYetValid));
    // Current main contract: the interval is the inclusive
    // `[valid_from, valid_until]` (`ExistsAck::is_valid_at`:
    // `now <= valid_until`, "valid through this time"); expiry starts
    // at `valid_until + 1`.
    assert!(verify(&decoded, 2_000).is_ok());
    assert_eq!(verify(&decoded, 2_001), Err(AckError::Expired));
    Ok(())
}

#[test]
fn tampered_signature_and_wrong_b19_assertion_tag_fail_closed() {
    let key = SigningKey::from_bytes(&[0x44; 32]);
    let content = b"immutable-object-bytes";
    let mut ack = build_signed_ack(&key, content);

    // Flip one bit in signature -> must fail BadSignature.
    ack.signature[0] ^= 0x01;
    assert_eq!(verify(&ack, 1_500), Err(AckError::BadSignature));

    // Mutate the B19 kind tag byte in the encoded wire payload from TAG_VERIFIED_PRESENT
    // to TAG_ACCEPTED or TAG_RETAINED_UNTIL -> decode must fail WrongAssertion.
    let valid_wire = build_signed_ack(&key, content).encode();
    // Exact tag offset: RECEIPT_DOMAIN followed by 32-byte receipt_id.
    let tag_offset = id_core::existence_receipt::RECEIPT_DOMAIN.len() + 32;
    assert_eq!(valid_wire[tag_offset], TAG_VERIFIED_PRESENT);

    let mut accepted_wire = valid_wire.clone();
    accepted_wire[tag_offset] = TAG_ACCEPTED;
    assert_eq!(
        SignedAck::decode(&accepted_wire),
        Err(AckError::WrongAssertion(TAG_ACCEPTED))
    );

    let mut retained_wire = valid_wire;
    retained_wire[tag_offset] = TAG_RETAINED_UNTIL;
    assert_eq!(
        SignedAck::decode(&retained_wire),
        Err(AckError::WrongAssertion(TAG_RETAINED_UNTIL))
    );
}
