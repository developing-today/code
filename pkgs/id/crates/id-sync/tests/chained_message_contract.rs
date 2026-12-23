#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    CHAINED_MESSAGE_KIND, ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, MAX_HOPS,
    RelayedMessage,
};

#[test]
fn chained_envelope_sign_verify_and_dedupe_set() {
    assert_eq!(CHAINED_MESSAGE_KIND, "chained.message");
    assert_eq!(DEFAULT_MAX_HOPS, 4);
    assert_eq!(MAX_HOPS, 64);

    let origin_key = SigningKey::from_bytes(&[11u8; 32]);
    let env = ChainedEnvelope::signed(
        &origin_key,
        "group-alpha",
        1,
        Vec::new(),
        "chat",
        ChainedContent::Inline {
            bytes: b"hello".to_vec(),
        },
        1_000,
    )
    .unwrap();
    assert!(env.validate().is_ok());
    assert!(env.verify().is_ok());

    let msg_id = env.message_id().unwrap();
    let mut dedupe = DedupeSet::new();
    assert!(dedupe.is_empty());
    assert!(dedupe.observe(&env).unwrap());
    assert!(!dedupe.observe(&env).unwrap());
    assert!(dedupe.contains(&msg_id));
    assert_eq!(dedupe.len(), 1);
}

#[test]
fn relayed_message_appends_and_checks_signed_hops() {
    let origin_key = SigningKey::from_bytes(&[12u8; 32]);
    let relay_key = SigningKey::from_bytes(&[13u8; 32]);
    let env = ChainedEnvelope::signed(
        &origin_key,
        "group-beta",
        1,
        Vec::new(),
        "note",
        ChainedContent::Inline {
            bytes: b"hop-test".to_vec(),
        },
        2_000,
    )
    .unwrap();

    let mut relayed = RelayedMessage::new(env);
    assert!(relayed.verify_envelope().is_ok());
    let hop = relayed.append_hop(&relay_key, 2_050).unwrap();
    assert!(hop.verify(&relayed.message_id().unwrap()).is_ok());
    assert!(relayed.check_hops().is_ok());
}
