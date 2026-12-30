//! Pass-3 property-based audit tests for `id_store::chain`
//! (Refs #3814, #3799).
//!
//! Validates:
//! - Canonical CBOR `sign` -> `decode` round-trips across arbitrary keys,
//!   sequence numbers, backlinks, optional bodies, valid NFC `kind` strings,
//!   optional `group` hashes, and `0..=MAX_AFTER` distinct causal frontiers,
//!   plus deterministic event ID stability and fail-closed rejection on
//!   single-byte wire tampering.
//! - Boundary and structural validation: `KindLength` for empty or oversized
//!   kinds (`> MAX_KIND_BYTES`), `TooManyAfter` (`> MAX_AFTER`),
//!   `DuplicateAfter`, `UnexpectedBacklink` (seq 0 with backlink), and
//!   `MissingBacklink` (seq >= 1 without backlink).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::chain::{ChainError, ChainExt, MAX_AFTER, MAX_KIND_BYTES, decode, sign};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn make_ext(kind: String, group: Option<Hash>, after: Vec<Hash>) -> ChainExt {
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

fn generic_kind_strategy() -> BoxedStrategy<String> {
    proptest::string::string_regex("custom\\.[a-z0-9_]{1,24}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("custom.event".to_owned()).boxed())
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Signing a valid generic `ChainExt` header and decoding the resulting
    /// bytes must round-trip with identical event ID, bytes, sequence number,
    /// and extension payload, and any single-byte flip must fail closed.
    #[test]
    fn prop_sign_decode_roundtrip_id_stability_and_tamper_rejection(
        key_seed in any::<[u8; 32]>(),
        seq_num in 0u32..=10_000u32,
        kind in generic_kind_strategy(),
        has_group in any::<bool>(),
        after_len in 0usize..=MAX_AFTER,
        body in prop::option::of(prop::collection::vec(any::<u8>(), 0..=256)),
        salt in any::<u64>(),
        flip_idx in 0usize..=4096usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let backlink = if seq_num == 0 {
            None
        } else {
            Some(Hash::digest(seq_num.to_le_bytes()))
        };
        let group = has_group.then(|| Hash::digest(salt.to_be_bytes()));
        let after = distinct_hashes(after_len, salt);
        let ext = make_ext(kind, group, after);

        let signed = sign(&key, seq_num, backlink, body.as_deref(), ext.clone()).unwrap();
        let decoded = decode(&signed.bytes).unwrap();

        assert_eq!(decoded.id, signed.id);
        assert_eq!(decoded.bytes, signed.bytes);
        assert_eq!(decoded.header.seq_num, seq_num);
        assert_eq!(decoded.header.extensions, ext);
        assert_eq!(decoded.id, Hash::digest(&signed.bytes));

        // Single-byte wire tampering must fail closed.
        let mut tampered = signed.bytes.clone();
        let pos = flip_idx % tampered.len();
        tampered[pos] ^= 0xFF;
        assert!(decode(&tampered).is_err());
    }

    /// `ChainExt::validate` and `sign` must reject boundary violations: empty
    /// or `> MAX_KIND_BYTES` kind, `> MAX_AFTER` causal frontier entries,
    /// duplicate `after` entries, seq 0 with a backlink, and seq >= 1 without
    /// a backlink.
    #[test]
    fn prop_chain_ext_bounds_duplicate_after_and_backlink_rules(
        key_seed in any::<[u8; 32]>(),
        extra_kind_len in 1usize..=32usize,
        extra_after in 1usize..=8usize,
        nonzero_seq in 1u32..=10_000u32,
        salt in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);

        // Empty kind -> KindLength(0).
        let empty_ext = make_ext(String::new(), None, Vec::new());
        assert!(matches!(empty_ext.validate(), Err(ChainError::KindLength(0))));

        // Oversized kind -> KindLength(len).
        let long_len = MAX_KIND_BYTES + extra_kind_len;
        let long_ext = make_ext("a".repeat(long_len), None, Vec::new());
        assert!(matches!(
            long_ext.validate(),
            Err(ChainError::KindLength(n)) if n == long_len
        ));

        // Too many after entries -> TooManyAfter(len).
        let too_many_len = MAX_AFTER + extra_after;
        let too_many_ext = make_ext(
            "custom.ok".to_owned(),
            None,
            distinct_hashes(too_many_len, salt),
        );
        assert!(matches!(
            too_many_ext.validate(),
            Err(ChainError::TooManyAfter(n)) if n == too_many_len
        ));

        // Duplicate after hash -> DuplicateAfter.
        let dup_hash = Hash::digest(salt.to_le_bytes());
        let dup_ext = make_ext("custom.ok".to_owned(), None, vec![dup_hash, dup_hash]);
        assert!(matches!(dup_ext.validate(), Err(ChainError::DuplicateAfter)));

        // Seq 0 with Some(backlink) -> UnexpectedBacklink.
        let ok_ext = make_ext("custom.ok".to_owned(), None, Vec::new());
        assert!(matches!(
            sign(&key, 0, Some(dup_hash), None, ok_ext.clone()),
            Err(ChainError::UnexpectedBacklink)
        ));

        // Seq >= 1 with None backlink -> MissingBacklink(nonzero_seq).
        assert!(matches!(
            sign(&key, nonzero_seq, None, None, ok_ext),
            Err(ChainError::MissingBacklink(s)) if s == nonzero_seq
        ));
    }
}
