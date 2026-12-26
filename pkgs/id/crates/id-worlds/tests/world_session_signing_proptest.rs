//! Property-based tests for [`id_worlds::world_session`] module signing
//! primitives (`src/world_session/signing.rs`).
//!
//! Covers canonical `module_hash` determinism, domain-separated BLAKE3
//! `module_signing_message` framing, Ed25519 sign/verify round-trips,
//! single-byte tamper sensitivity, and constant-time `secret_eq` semantics.

use ed25519_dalek::{Signer as _, SigningKey};
use id_worlds::world_session::{module_hash, module_signing_message, secret_eq};
use proptest::prelude::*;

const DOMAIN_PREFIX: &[u8] = b"developing-today/id-world-module/v1\0";

proptest! {
    #[test]
    fn module_hash_is_deterministic_and_sensitive_to_payload_changes(
        payload in prop::collection::vec(any::<u8>(), 1..512),
        flip_idx_raw in any::<usize>(),
        flip_mask in 1_u8..=255_u8,
    ) {
        let h1 = module_hash(&payload);
        let h2 = module_hash(&payload);
        prop_assert_eq!(&h1, &h2);
        prop_assert!(!h1.is_empty());

        let mut mutated = payload.clone();
        let idx = flip_idx_raw % mutated.len();
        mutated[idx] ^= flip_mask;
        let h_mut = module_hash(&mutated);
        prop_assert_ne!(h1, h_mut);
    }

    #[test]
    fn module_signing_message_has_exact_domain_prefix_and_blake3_digest(
        payload in prop::collection::vec(any::<u8>(), 0..1024),
    ) {
        let msg = module_signing_message(&payload);
        prop_assert_eq!(msg.len(), DOMAIN_PREFIX.len() + 32);
        prop_assert_eq!(&msg[..DOMAIN_PREFIX.len()], DOMAIN_PREFIX);

        let expected_digest = blake3::hash(&payload);
        prop_assert_eq!(&msg[DOMAIN_PREFIX.len()..], expected_digest.as_bytes());
    }

    #[test]
    fn ed25519_sign_and_verify_strict_roundtrip_on_module_signing_message(
        key_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..512),
        flip_idx_raw in any::<usize>(),
        flip_mask in 1_u8..=255_u8,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let verifying_key = signing_key.verifying_key();
        let msg = module_signing_message(&payload);
        let sig = signing_key.sign(&msg);

        prop_assert!(verifying_key.verify_strict(&msg, &sig).is_ok());

        let mut tampered = payload;
        let idx = flip_idx_raw % tampered.len();
        tampered[idx] ^= flip_mask;
        let tampered_msg = module_signing_message(&tampered);
        prop_assert!(verifying_key.verify_strict(&tampered_msg, &sig).is_err());
    }

    #[test]
    fn secret_eq_is_reflexive_symmetric_and_rejects_any_diff(
        a in prop::collection::vec(any::<u8>(), 0..128),
        b in prop::collection::vec(any::<u8>(), 0..128),
        extra in any::<u8>(),
    ) {
        prop_assert!(secret_eq(&a, &a));
        prop_assert_eq!(secret_eq(&a, &b), a == b);
        prop_assert_eq!(secret_eq(&a, &b), secret_eq(&b, &a));

        let mut longer = a.clone();
        longer.push(extra);
        prop_assert!(!secret_eq(&a, &longer));
        prop_assert!(!secret_eq(&longer, &a));
    }

    #[test]
    fn secret_eq_rejects_single_bit_flip(
        secret in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx_raw in any::<usize>(),
        bit in 0_u8..8_u8,
    ) {
        let mut flipped = secret.clone();
        let idx = flip_idx_raw % flipped.len();
        flipped[idx] ^= 1_u8 << bit;
        prop_assert!(!secret_eq(&secret, &flipped));
    }
}
