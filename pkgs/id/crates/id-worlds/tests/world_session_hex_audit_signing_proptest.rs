//! Property-based tests for `world_session` bounded hex encoding,
//! domain-separated module signing helpers, constant-time secret comparison,
//! and invite/session boundary invariants.
//!
//! Refs #20785

use id_worlds::world_session::{
    INVITE_DEFAULT_SECS, INVITE_MAX_SECS, MAX_ADMIN_TOKEN_BYTES, MAX_FRAME_BYTES,
    MAX_WORLD_MODULE_BYTES, MAX_WORLD_MODULE_CHUNK_BYTES, ModuleSignature, check_invite_bounds,
    decode_hex, encode_hex, module_hash, module_signing_message, secret_eq,
};
use proptest::prelude::*;

const MODULE_SIGNING_DOMAIN: &[u8] = b"developing-today/id-world-module/v1\0";

proptest! {
    #[test]
    fn prop_encode_decode_hex_roundtrip_and_case_insensitivity(
        bytes in proptest::collection::vec(any::<u8>(), 0..=2048),
    ) {
        let encoded = encode_hex(&bytes);
        prop_assert_eq!(encoded.len(), bytes.len().saturating_mul(2));
        prop_assert!(encoded.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(decode_hex(&encoded), Some(bytes.clone()));
        prop_assert_eq!(decode_hex(&encoded.to_ascii_uppercase()), Some(bytes));
    }

    #[test]
    fn prop_decode_hex_rejects_odd_length_and_non_hex_bytes(
        bytes in proptest::collection::vec(any::<u8>(), 1..=256),
        bad_idx in any::<prop::sample::Index>(),
        bad_byte in (0_u8..=127_u8).prop_filter("non-hex ascii", |b| !b.is_ascii_hexdigit()),
    ) {
        let encoded = encode_hex(&bytes);
        // Odd length is always rejected.
        let mut odd = encoded.clone();
        odd.push('a');
        prop_assert_eq!(decode_hex(&odd), None);

        // Corrupting any single byte to a non-hex ASCII character is rejected.
        let mut corrupted = encoded.into_bytes();
        let idx = bad_idx.index(corrupted.len());
        corrupted[idx] = bad_byte;
        if let Ok(corrupted_str) = String::from_utf8(corrupted) {
            prop_assert_eq!(decode_hex(&corrupted_str), None);
        }
    }

    #[test]
    fn prop_module_signing_message_has_domain_prefix_and_changes_on_flip(
        wasm in proptest::collection::vec(any::<u8>(), 1..=2048),
        flip_idx in any::<prop::sample::Index>(),
    ) {
        let msg = module_signing_message(&wasm);
        prop_assert!(msg.starts_with(MODULE_SIGNING_DOMAIN));
        prop_assert_eq!(msg.len(), MODULE_SIGNING_DOMAIN.len().saturating_add(32));
        prop_assert_eq!(&msg, &module_signing_message(&wasm));

        let mut mutated = wasm;
        let idx = flip_idx.index(mutated.len());
        mutated[idx] ^= 0x01;
        prop_assert_ne!(msg, module_signing_message(&mutated));
    }

    #[test]
    fn prop_module_hash_is_deterministic_and_sensitive_to_single_bit_flip(
        wasm in proptest::collection::vec(any::<u8>(), 1..=2048),
        flip_idx in any::<prop::sample::Index>(),
    ) {
        let h1 = module_hash(&wasm);
        let h2 = module_hash(&wasm);
        prop_assert!(!h1.is_empty());
        prop_assert_eq!(&h1, &h2);

        let mut mutated = wasm;
        let idx = flip_idx.index(mutated.len());
        mutated[idx] ^= 0x01;
        prop_assert_ne!(h1, module_hash(&mutated));
    }

    #[test]
    fn prop_secret_eq_is_reflexive_symmetric_and_rejects_mutations(
        a in proptest::collection::vec(any::<u8>(), 0..=256),
        b in proptest::collection::vec(any::<u8>(), 0..=256),
        extra in any::<u8>(),
    ) {
        prop_assert!(secret_eq(&a, &a));
        prop_assert_eq!(secret_eq(&a, &b), secret_eq(&b, &a));
        prop_assert_eq!(secret_eq(&a, &b), a == b);

        let mut longer = a.clone();
        longer.push(extra);
        prop_assert!(!secret_eq(&a, &longer));

        if let Some(first) = a.first() {
            let mut flipped = a.clone();
            flipped[0] = first ^ 0x01;
            prop_assert!(!secret_eq(&a, &flipped));
        }
    }

    #[test]
    fn prop_check_invite_bounds_enforces_lifetime_and_uses_invariants(
        expires_in_secs in prop::option::of(prop_oneof![
            Just(0_u64),
            1_u64..=INVITE_MAX_SECS,
            (INVITE_MAX_SECS.saturating_add(1))..=u64::MAX,
        ]),
        uses in prop::option::of(prop_oneof![Just(0_u32), 1_u32..=10_000_u32]),
    ) {
        let res = check_invite_bounds(expires_in_secs, uses);
        let lifetime_ok = expires_in_secs.is_none_or(|s| (1..=INVITE_MAX_SECS).contains(&s));
        let uses_ok = uses != Some(0);
        prop_assert_eq!(res.is_ok(), lifetime_ok && uses_ok);
    }

    #[test]
    fn prop_module_signature_serde_roundtrip(
        pk_bytes in proptest::collection::vec(any::<u8>(), 0..=32),
        sig_bytes in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let public_key = encode_hex(&pk_bytes);
        let signature = encode_hex(&sig_bytes);
        let value = ModuleSignature {
            public_key: public_key.clone(),
            signature: signature.clone(),
        };
        let encoded = serde_json::to_string(&value);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<ModuleSignature, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(parsed) = decoded {
                prop_assert_eq!(parsed.public_key, public_key);
                prop_assert_eq!(parsed.signature, signature);
            }
        }
    }
}

#[test]
fn decode_hex_rejects_oversized_frame_bound_and_constants_are_ordered() {
    let oversized = "ab".repeat(MAX_FRAME_BYTES.saturating_add(1));
    assert_eq!(decode_hex(&oversized), None);
    assert!(INVITE_DEFAULT_SECS >= 1);
    assert!(INVITE_DEFAULT_SECS <= INVITE_MAX_SECS);
    assert!(MAX_ADMIN_TOKEN_BYTES > 0);
    assert!(MAX_WORLD_MODULE_CHUNK_BYTES > 0);
    assert!(MAX_WORLD_MODULE_CHUNK_BYTES <= MAX_WORLD_MODULE_BYTES);
    assert!(MAX_FRAME_BYTES > 0);
}
