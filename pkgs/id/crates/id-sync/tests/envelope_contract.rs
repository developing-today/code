#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind, FRIEND_ENVELOPE_DOMAIN};

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn envelope_signs_verifies_and_rejects_mismatch_or_tamper() {
    assert!(!FRIEND_ENVELOPE_DOMAIN.is_empty());

    let alice_key = SigningKey::from_bytes(&[11u8; 32]);
    let bob_key = SigningKey::from_bytes(&[22u8; 32]);
    let alice = hex_encode(&alice_key.verifying_key().to_bytes());
    let bob = hex_encode(&bob_key.verifying_key().to_bytes());

    // Sender account must match signing key.
    assert!(
        Envelope::signed(
            &alice_key,
            EnvelopeKind::FriendRequest,
            &bob,
            &alice,
            "world-1",
            None,
            1_700_000_000_000,
        )
        .is_err()
    );

    let mut env = Envelope::signed(
        &alice_key,
        EnvelopeKind::FriendRequest,
        &alice,
        &bob,
        "world-1",
        None,
        1_700_000_000_000,
    )
    .unwrap();
    assert!(env.verify().is_ok());

    // Tampering with the audience invalidates the signature.
    env.audience = "world-2".to_owned();
    assert!(env.verify().is_err());
}
