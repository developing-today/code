#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::recovery_codes::{RecoveryCommitment, RecoverySeed, RecoverySlot};
use sha2::{Digest, Sha256};

#[test]
fn commitment_is_sha256_of_raw_verifying_key_bytes() {
    let id = [0x42u8; 32];
    let slot = RecoverySlot::new(4).unwrap();
    let seed = RecoverySeed::from_entropy([0x11u8; 13]);
    let pk = seed.public_key(&id, slot);
    let expected: [u8; 32] = Sha256::digest(pk.as_bytes()).into();

    assert_eq!(
        RecoveryCommitment::of_public_key(&pk),
        RecoveryCommitment(expected)
    );
    assert_eq!(seed.commitment(&id, slot), RecoveryCommitment(expected));
}
