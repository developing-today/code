#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::recovery_codes::{RecoveryCommitment, RecoverySeed, RecoverySlot};

#[test]
fn hkdf_keys_and_commitments_are_deterministic_and_domain_isolated() {
    let seed = RecoverySeed::from_entropy([0x33u8; 13]);
    let id_a = [0x11u8; 32];
    let id_b = [0x22u8; 32];
    let s0 = RecoverySlot::new(0).unwrap();
    let s1 = RecoverySlot::new(1).unwrap();

    let sk_a0 = seed.signing_key(&id_a, s0);
    let pk_a0 = seed.public_key(&id_a, s0);
    assert_eq!(sk_a0.verifying_key(), pk_a0);
    assert_eq!(
        seed.commitment(&id_a, s0),
        RecoveryCommitment::of_public_key(&pk_a0)
    );

    // Different slot produces different key and commitment.
    let pk_a1 = seed.public_key(&id_a, s1);
    assert_ne!(pk_a0, pk_a1);
    assert_ne!(seed.commitment(&id_a, s0), seed.commitment(&id_a, s1));

    // Different identity produces different key and commitment.
    let pk_b0 = seed.public_key(&id_b, s0);
    assert_ne!(pk_a0, pk_b0);
    assert_ne!(seed.commitment(&id_a, s0), seed.commitment(&id_b, s0));
}
