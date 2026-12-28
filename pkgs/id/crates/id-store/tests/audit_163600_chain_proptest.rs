//! Property-based audit tests for `id_store::chain` (run 163600).
//!
//! Audits `pkgs/id/crates/id-store/src/chain.rs` (Rank #1, seed `01c0915952`):
//! - Canonical CBOR sign/decode round-trip and BLAKE3 operation ID determinism
//! - Sequence number vs. backlink invariants (`UnexpectedBacklink`, `MissingBacklink`)
//! - `ChainExt::validate` bounds (`MAX_AFTER`, duplicate `after`, `kind` length and NFC)
//! - Single-bit tamper rejection on encoded signed event headers
//!
//! Refs #4405, #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::chain::{
    ChainError, ChainExt, DOMAIN_TAG, MAX_AFTER, MAX_KIND_BYTES, decode, sign,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn base_ext(kind: String, group: Option<Hash>, after: Vec<Hash>) -> ChainExt {
    ChainExt {
        kind,
        group,
        after,
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    }
}

fn custom_kind_strategy() -> impl Strategy<Value = String> {
    // Prefix with "audit." so kinds never collide with reserved op vocabularies
    // while exercising lengths across 7..=MAX_KIND_BYTES.
    "[a-z0-9._-]{1,58}".prop_map(|suffix| format!("audit.{suffix}"))
}

fn distinct_hashes(count: usize, salt: u64) -> Vec<Hash> {
    (0..count)
        .map(|i| {
            let mut buf = [0u8; 16];
            buf[..8].copy_from_slice(&salt.to_le_bytes());
            buf[8..].copy_from_slice(&(i as u64).to_le_bytes());
            Hash::digest(buf)
        })
        .collect()
}

#[test]
fn domain_tag_and_limits_are_stable() {
    assert_eq!(DOMAIN_TAG, "id.events.v1");
    assert_eq!(MAX_AFTER, 32);
    assert_eq!(MAX_KIND_BYTES, 64);
}

proptest! {
    #[test]
    fn sign_then_decode_round_trips_for_valid_extensions(
        key_bytes in any::<[u8; 32]>(),
        seq_num in 0u32..10_000u32,
        backlink_seed in any::<[u8; 8]>(),
        has_group in any::<bool>(),
        group_seed in any::<[u8; 8]>(),
        after_count in 0usize..=MAX_AFTER,
        after_salt in any::<u64>(),
        body in prop::option::of(prop::collection::vec(any::<u8>(), 0..64)),
        kind in custom_kind_strategy(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let backlink = if seq_num == 0 {
            None
        } else {
            Some(Hash::digest(backlink_seed))
        };
        let group = has_group.then(|| Hash::digest(group_seed));
        let after = distinct_hashes(after_count, after_salt);
        let ext = base_ext(kind, group, after);

        let signed = sign(&key, seq_num, backlink, body.as_deref(), ext.clone())
            .expect("valid extension and matching backlink must sign");
        prop_assert_eq!(signed.id, Hash::digest(&signed.bytes));
        prop_assert_eq!(&signed.header.extensions, &ext);

        let decoded = decode(&signed.bytes).expect("signed event bytes must decode canonically");
        prop_assert_eq!(decoded.id, signed.id);
        prop_assert_eq!(decoded.bytes, signed.bytes);
        prop_assert_eq!(decoded.header.extensions, signed.header.extensions);
    }

    #[test]
    fn sign_rejects_backlink_and_seq_mismatch(
        key_bytes in any::<[u8; 32]>(),
        nonzero_seq in 1u32..100_000u32,
        backlink_seed in any::<[u8; 8]>(),
        kind in custom_kind_strategy(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let ext = base_ext(kind, None, Vec::new());

        let err_zero = sign(&key, 0, Some(Hash::digest(backlink_seed)), None, ext.clone());
        prop_assert!(matches!(err_zero, Err(ChainError::UnexpectedBacklink)));

        let err_nonzero = sign(&key, nonzero_seq, None, None, ext);
        prop_assert!(matches!(err_nonzero, Err(ChainError::MissingBacklink(seq)) if seq == nonzero_seq));
    }

    #[test]
    fn validate_rejects_too_many_after_and_duplicate_after(
        extra in 1usize..=16usize,
        salt in any::<u64>(),
        dup_len in 2usize..=MAX_AFTER,
        dup_pos_a in 0usize..MAX_AFTER,
        dup_pos_b in 0usize..MAX_AFTER,
        kind in custom_kind_strategy(),
    ) {
        let too_many = distinct_hashes(MAX_AFTER + extra, salt);
        let ext_too_many = base_ext(kind.clone(), None, too_many);
        prop_assert!(matches!(
            ext_too_many.validate(),
            Err(ChainError::TooManyAfter(n)) if n == MAX_AFTER + extra
        ));

        let mut dup = distinct_hashes(dup_len, salt);
        let a = dup_pos_a % dup_len;
        let b = if dup_pos_b % dup_len == a {
            (a + 1) % dup_len
        } else {
            dup_pos_b % dup_len
        };
        dup[b] = dup[a];
        let ext_dup = base_ext(kind, None, dup);
        prop_assert!(matches!(ext_dup.validate(), Err(ChainError::DuplicateAfter)));
    }

    #[test]
    fn validate_rejects_invalid_kind_length_and_non_nfc(
        overflow in 1usize..=32usize,
        prefix in "[a-z]{1,10}",
    ) {
        let empty = base_ext(String::new(), None, Vec::new());
        prop_assert!(matches!(empty.validate(), Err(ChainError::KindLength(0))));

        let long_kind = "a".repeat(MAX_KIND_BYTES + overflow);
        let oversized = base_ext(long_kind, None, Vec::new());
        prop_assert!(matches!(
            oversized.validate(),
            Err(ChainError::KindLength(n)) if n == MAX_KIND_BYTES + overflow
        ));

        // U+0065 'e' + U+0301 combining acute accent is NFD, not NFC (U+00E9).
        let nfd_kind = format!("audit.{prefix}e\u{0301}");
        let non_nfc = base_ext(nfd_kind, None, Vec::new());
        prop_assert!(matches!(non_nfc.validate(), Err(ChainError::KindNotNfc)));
    }

    #[test]
    fn decode_rejects_single_bit_flip_in_signed_bytes(
        key_bytes in any::<[u8; 32]>(),
        kind in custom_kind_strategy(),
        byte_index_seed in any::<usize>(),
        bit_shift in 0u8..8u8,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let ext = base_ext(kind, None, Vec::new());
        let signed = sign(&key, 0, None, None, ext).expect("valid event must sign");
        prop_assert!(!signed.bytes.is_empty());

        let mut tampered = signed.bytes.clone();
        let idx = byte_index_seed % tampered.len();
        tampered[idx] ^= 1u8 << bit_shift;

        prop_assert!(decode(&tampered).is_err());
    }
}
