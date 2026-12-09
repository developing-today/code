#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::chain;
use id_worlds::world::signed::{MOVE_KIND, MoveChain, sign_move, world_group};

#[test]
fn move_chain_verifies_and_advances_sequential_signed_moves() {
    assert_eq!(MOVE_KIND, "world.move");
    assert_ne!(world_group("world-a"), world_group("world-b"));

    let key = SigningKey::from_bytes(&[61_u8; 32]);
    let author = key.verifying_key().to_bytes();
    let mut mc = MoveChain::new();
    assert_eq!(mc.next_seq(), 0);
    assert!(mc.frontier().is_none());

    let ev0 = sign_move(&key, "world-a", 0, None, b"step-0").unwrap();
    let raw0 = chain::encode(&ev0).unwrap();
    let accepted0 = mc.verify_and_accept(&raw0, "world-a", b"step-0", &author).unwrap();
    assert_eq!(mc.next_seq(), 1);
    assert_eq!(mc.frontier(), Some(accepted0.id));

    let ev1 = sign_move(&key, "world-a", 1, mc.frontier(), b"step-1").unwrap();
    let raw1 = chain::encode(&ev1).unwrap();
    let verified1 = mc.verify(&raw1, "world-a", b"step-1", &author).unwrap();
    mc.accept(&verified1);
    assert_eq!(mc.next_seq(), 2);
}

#[test]
fn move_chain_rejects_blank_world_and_wrong_input_bytes() {
    let key = SigningKey::from_bytes(&[62_u8; 32]);
    let author = key.verifying_key().to_bytes();
    assert!(sign_move(&key, "   ", 0, None, b"x").is_err());

    let ev = sign_move(&key, "world-a", 0, None, b"expected").unwrap();
    let raw = chain::encode(&ev).unwrap();
    let mc = MoveChain::new();
    assert!(mc.verify(&raw, "world-a", b"tampered", &author).is_err());
    assert!(mc.verify(&raw, "world-b", b"expected", &author).is_err());
}
