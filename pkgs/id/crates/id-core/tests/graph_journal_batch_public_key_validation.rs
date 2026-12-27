//! ABI.md drift audit (20261227-072155, base b17567ca2286): verified zero ABI drift
//! against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`. Pure safe Rust integration test
//! verifying `validate_ed25519_public_key` and Ed25519 batch size constants with
//! zero `unsafe` blocks, zero FFI exports, and zero Roc host ABI bindings.
//! Refs #20792, Refs #20785.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::journal::JournalError;
use id_core::graph::journal_batch::{
    DEFAULT_ED25519_BATCH_SIZE, MAX_ED25519_BATCH_SIZE, MIN_ED25519_BATCH_SIZE,
    validate_ed25519_public_key,
};

#[test]
fn batch_constants_and_public_key_validation_rules() {
    assert_eq!(MIN_ED25519_BATCH_SIZE, 1);
    assert_eq!(DEFAULT_ED25519_BATCH_SIZE, 128);
    assert_eq!(MAX_ED25519_BATCH_SIZE, 256);

    let key = SigningKey::from_bytes(&[81u8; 32]);
    let pk = key.verifying_key().to_bytes();
    assert!(validate_ed25519_public_key(&pk, "body.key").is_ok());

    // Identity point [1, 0, ..., 0] is a small-order weak Ed25519 point.
    let mut identity = [0u8; 32];
    identity[0] = 1;
    assert!(matches!(
        validate_ed25519_public_key(&identity, "body.key"),
        Err(JournalError::WeakKey { field: "body.key" })
    ));

    // Order-2 point (0, -1) = [0xec, 0xff, ..., 0x7f] is also small-order weak.
    let mut order2 = [0xFFu8; 32];
    order2[0] = 0xEC;
    order2[31] = 0x7F;
    assert!(matches!(
        validate_ed25519_public_key(&order2, "writer_set.writers"),
        Err(JournalError::WeakKey {
            field: "writer_set.writers"
        })
    ));

    // All-0xFF is not a valid canonical compressed EdwardsY encoding.
    let invalid = [0xFFu8; 32];
    assert!(matches!(
        validate_ed25519_public_key(&invalid, "body.key"),
        Err(JournalError::InvalidField {
            field: "body.key",
            ..
        })
    ));
}
