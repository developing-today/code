// ABI scope: host-side Rust integration test for `id_worlds::world::signed`;
// defines no C/WASM FFI exports or Roc platform shims. Guest-to-host ABI
// contracts live in `pkgs/id/examples/roc-world/ABI.md`,
// `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::signed::{MOVE_KIND, MoveChain, sign_move, world_group};
use p2panda_core::SigningKey;

#[test]
fn move_chain_verifies_and_advances_sequential_signed_moves() {
    assert_eq!(MOVE_KIND, "world.move");
    assert_ne!(world_group("world-a"), world_group("world-b"));

    // `sign_move` takes the p2panda signing key (src/world/signed.rs),
    // not the ed25519-dalek newtype of the same name.
    let key = SigningKey::from_bytes(&[61_u8; 32]);
    let author = *key.verifying_key().as_bytes();
    let mut mc = MoveChain::new();
    assert_eq!(mc.next_seq(), 0);
    assert!(mc.frontier().is_none());

    // A signed `Event` carries its canonical bytes in the pub `bytes`
    // field (id-store chain.rs); `chain::encode` no longer exists.
    let ev0 = sign_move(&key, "world-a", 0, None, b"step-0").unwrap();
    let accepted0 = mc
        .verify_and_accept(&ev0.bytes, "world-a", b"step-0", &author)
        .unwrap();
    assert_eq!(mc.next_seq(), 1);
    assert_eq!(mc.frontier(), Some(accepted0.id));

    let ev1 = sign_move(&key, "world-a", 1, mc.frontier(), b"step-1").unwrap();
    let verified1 = mc
        .verify(&ev1.bytes, "world-a", b"step-1", &author)
        .unwrap();
    mc.accept(&verified1);
    assert_eq!(mc.next_seq(), 2);
}

#[test]
fn move_chain_rejects_blank_world_and_wrong_input_bytes() {
    let key = SigningKey::from_bytes(&[62_u8; 32]);
    let author = *key.verifying_key().as_bytes();
    assert!(sign_move(&key, "   ", 0, None, b"x").is_err());

    let ev = sign_move(&key, "world-a", 0, None, b"expected").unwrap();
    let mc = MoveChain::new();
    assert!(
        mc.verify(&ev.bytes, "world-a", b"tampered", &author)
            .is_err()
    );
    assert!(
        mc.verify(&ev.bytes, "world-b", b"expected", &author)
            .is_err()
    );
}
