//! Property-based tests for `world_session` signing, hex encoding/decoding,
//! constant-time secret comparison, and invite-bounds validation.
//!
//! Audited modules (Wave 5, run `20261223-232302`):
//! - `src/world_session/preflight/mod.rs`
//! - `src/world_session/records_query.rs`
//! - `src/world_session/read_only.rs`
//! - `src/world_session/resume.rs`
//! - `src/world_session/signing.rs`
//!
//! Refs #20785

use id_worlds::world_session::{
    INVITE_DEFAULT_SECS, INVITE_MAX_SECS, check_invite_bounds, decode_hex, encode_hex, module_hash,
    module_signing_message, secret_eq,
};
use proptest::prelude::*;

const SIGNING_DOMAIN_PREFIX: &[u8] = b"developing-today/id-world-module/v1\0";

proptest! {
    #[test]
    fn module_hash_is_deterministic_and_non_empty(wasm in prop::collection::vec(any::<u8>(), 0..512)) {
        let h1 = module_hash(&wasm);
        let h2 = module_hash(&wasm);
        prop_assert_eq!(&h1, &h2);
        prop_assert!(!h1.is_empty());
    }

    #[test]
    fn module_hash_distinguishes_distinct_payloads(
        a in prop::collection::vec(any::<u8>(), 0..256),
        b in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        prop_assume!(a != b);
        prop_assert_ne!(module_hash(&a), module_hash(&b));
    }

    #[test]
    fn module_signing_message_has_domain_prefix_and_fixed_blake3_tail(
        wasm in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let msg = module_signing_message(&wasm);
        prop_assert!(msg.starts_with(SIGNING_DOMAIN_PREFIX));
        prop_assert_eq!(msg.len(), SIGNING_DOMAIN_PREFIX.len() + 32);
        prop_assert_eq!(msg, module_signing_message(&wasm));
    }

    #[test]
    fn secret_eq_matches_slice_equality_and_is_symmetric(
        a in prop::collection::vec(any::<u8>(), 0..128),
        b in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assert!(secret_eq(&a, &a));
        prop_assert_eq!(secret_eq(&a, &b), a == b);
        prop_assert_eq!(secret_eq(&a, &b), secret_eq(&b, &a));
    }

    #[test]
    fn secret_eq_rejects_any_single_bit_flip(
        mut a in prop::collection::vec(any::<u8>(), 1..128),
        idx_raw in any::<usize>(),
        bit in 0_u8..8_u8,
    ) {
        let orig = a.clone();
        let idx = idx_raw % a.len();
        a[idx] ^= 1_u8 << bit;
        prop_assert!(!secret_eq(&orig, &a));
    }

    #[test]
    fn hex_encode_decode_roundtrips_all_byte_slices(
        bytes in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let encoded = encode_hex(&bytes);
        prop_assert_eq!(encoded.len(), bytes.len() * 2);
        prop_assert!(encoded.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(decode_hex(&encoded), Some(bytes));
    }

    #[test]
    fn decode_hex_rejects_odd_length_hex_strings(
        bytes in prop::collection::vec(any::<u8>(), 0..64),
        extra in prop::sample::select(vec!['0', '9', 'a', 'f']),
    ) {
        let mut encoded = encode_hex(&bytes);
        encoded.push(extra);
        prop_assert_eq!(decode_hex(&encoded), None);
    }

    #[test]
    fn decode_hex_rejects_non_hex_characters(
        prefix in prop::collection::vec(any::<u8>(), 0..16),
        bad in prop::sample::select(vec!['g', 'z', 'G', ' ', '-', '_', '!']),
    ) {
        let mut s = encode_hex(&prefix);
        s.push(bad);
        s.push('0');
        prop_assert_eq!(decode_hex(&s), None);
    }

    #[test]
    fn check_invite_bounds_accepts_valid_lifetime_and_uses(
        secs in prop::option::of(1_u64..=INVITE_MAX_SECS),
        uses in prop::option::of(1_u32..=u32::MAX),
    ) {
        prop_assert!(check_invite_bounds(secs, uses).is_ok());
    }

    #[test]
    fn check_invite_bounds_rejects_zero_or_overlong_lifetime(
        overlong in (INVITE_MAX_SECS + 1)..=(INVITE_MAX_SECS + 10_000_000),
        uses in prop::option::of(1_u32..=100_u32),
    ) {
        prop_assert!(check_invite_bounds(Some(0), uses).is_err());
        prop_assert!(check_invite_bounds(Some(overlong), uses).is_err());
    }

    #[test]
    fn check_invite_bounds_rejects_zero_uses(
        secs in prop::option::of(1_u64..=INVITE_MAX_SECS),
    ) {
        prop_assert!(check_invite_bounds(secs, Some(0)).is_err());
    }
}

#[test]
fn invite_constants_are_ordered_and_within_bounds() {
    assert!(INVITE_DEFAULT_SECS >= 1);
    assert!(INVITE_DEFAULT_SECS <= INVITE_MAX_SECS);
    assert!(check_invite_bounds(Some(INVITE_DEFAULT_SECS), Some(1)).is_ok());
    assert!(check_invite_bounds(Some(INVITE_MAX_SECS), None).is_ok());
}
