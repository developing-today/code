//! Deep property-based invariants for `id_worlds::world_session::signing`
//! (`module_hash`, `module_signing_message`, and `secret_eq`).
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world_session/signing.rs`
//! Run: `20261227-163416` (`Gemini`, `Refs #20785`).

use ed25519_dalek::{Signer as _, SigningKey};
use id_worlds::world_session::{module_hash, module_signing_message, secret_eq};
use proptest::prelude::*;

const DOMAIN_PREFIX: &[u8] = b"developing-today/id-world-module/v1\0";

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_module_hash_is_deterministic_hex_and_avalanche_sensitive(
        wasm in prop::collection::vec(any::<u8>(), 1..512),
        bit_index in 0_usize..4096_usize,
    ) {
        let h1 = module_hash(&wasm);
        let h2 = module_hash(&wasm);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(&h1, &iroh_blobs::Hash::new(&wasm).to_string());

        // Single-bit mutation must change the canonical module hash.
        let mut mutated = wasm.clone();
        let byte_idx = (bit_index / 8) % mutated.len();
        let mask = 1_u8 << (bit_index % 8);
        if let Some(b) = mutated.get_mut(byte_idx) {
            *b ^= mask;
        }
        prop_assert_ne!(module_hash(&mutated), h1);
    }

    #[test]
    fn prop_module_signing_message_domain_separation_and_ed25519_binding(
        wasm in prop::collection::vec(any::<u8>(), 1..512),
        key_bytes in prop::array::uniform32(any::<u8>()),
        bit_index in 0_usize..4096_usize,
    ) {
        let msg = module_signing_message(&wasm);
        prop_assert_eq!(msg.len(), DOMAIN_PREFIX.len() + 32);
        prop_assert!(msg.starts_with(DOMAIN_PREFIX));
        let digest = blake3::hash(&wasm);
        prop_assert_eq!(msg.get(DOMAIN_PREFIX.len()..), Some(digest.as_bytes().as_slice()));

        let key = SigningKey::from_bytes(&key_bytes);
        let verifying = key.verifying_key();
        let sig = key.sign(&msg);
        prop_assert!(verifying.verify_strict(&msg, &sig).is_ok());

        // Mutating any bit of the module invalidates the signature over the signing message.
        let mut mutated = wasm.clone();
        let byte_idx = (bit_index / 8) % mutated.len();
        let mask = 1_u8 << (bit_index % 8);
        if let Some(b) = mutated.get_mut(byte_idx) {
            *b ^= mask;
        }
        let mutated_msg = module_signing_message(&mutated);
        prop_assert_ne!(&mutated_msg, &msg);
        prop_assert!(verifying.verify_strict(&mutated_msg, &sig).is_err());
    }

    #[test]
    fn prop_secret_eq_equivalence_and_mutation_sensitivity(
        a in prop::collection::vec(any::<u8>(), 0..128),
        b in prop::collection::vec(any::<u8>(), 0..128),
        extra in any::<u8>(),
        bit_index in 0_usize..1024_usize,
    ) {
        // Reflexivity, symmetry, and exact slice equality.
        prop_assert!(secret_eq(&a, &a));
        prop_assert_eq!(secret_eq(&a, &b), a == b);
        prop_assert_eq!(secret_eq(&a, &b), secret_eq(&b, &a));

        // Extending by one byte always mismatches.
        let mut extended = a.clone();
        extended.push(extra);
        prop_assert!(!secret_eq(&a, &extended));
        prop_assert!(!secret_eq(&extended, &a));

        // Flipping any single bit in a non-empty secret always mismatches.
        if !a.is_empty() {
            let mut flipped = a.clone();
            let byte_idx = (bit_index / 8) % flipped.len();
            let mask = 1_u8 << (bit_index % 8);
            if let Some(byte) = flipped.get_mut(byte_idx) {
                *byte ^= mask;
            }
            prop_assert!(!secret_eq(&a, &flipped));
        }
    }
}
