//! Property-based tests for `id_store::range` (audit run 2026-12-25T07:53:44Z).
//!
//! Validates the 72-byte sync `Key` layout (`author[32] || seq_be[8] || id[32]`),
//! `KEY_LEN` invariants, and lexicographic key ordering agreement with
//! `(author, seq, id)` tuple ordering.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::range::{Id, KEY_LEN, Key};
use proptest::prelude::*;

fn pack_sync_key(author: [u8; 32], seq: u64, id: Id) -> Key {
    let mut key: Key = [0u8; KEY_LEN];
    key[0..32].copy_from_slice(&author);
    key[32..40].copy_from_slice(&seq.to_be_bytes());
    key[40..72].copy_from_slice(&id);
    key
}

fn unpack_sync_key(key: &Key) -> ([u8; 32], u64, Id) {
    let mut author = [0u8; 32];
    author.copy_from_slice(&key[0..32]);
    let mut seq_bytes = [0u8; 8];
    seq_bytes.copy_from_slice(&key[32..40]);
    let seq = u64::from_be_bytes(seq_bytes);
    let mut id: Id = [0u8; 32];
    id.copy_from_slice(&key[40..72]);
    (author, seq, id)
}

#[test]
fn range_key_len_and_type_sizes_match_contract() {
    assert_eq!(KEY_LEN, 72);
    assert_eq!(std::mem::size_of::<Key>(), KEY_LEN);
    assert_eq!(std::mem::size_of::<Id>(), 32);
    assert_eq!(32 + 8 + std::mem::size_of::<Id>(), KEY_LEN);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_sync_key_pack_unpack_roundtrip(
        author in any::<[u8; 32]>(),
        seq in any::<u64>(),
        id in any::<[u8; 32]>(),
    ) {
        let packed = pack_sync_key(author, seq, id);
        let (a2, s2, i2) = unpack_sync_key(&packed);
        prop_assert_eq!(a2, author);
        prop_assert_eq!(s2, seq);
        prop_assert_eq!(i2, id);
    }

    #[test]
    fn prop_sync_key_lexicographic_order_matches_tuple_order(
        a1 in any::<[u8; 32]>(),
        s1 in any::<u64>(),
        i1 in any::<[u8; 32]>(),
        a2 in any::<[u8; 32]>(),
        s2 in any::<u64>(),
        i2 in any::<[u8; 32]>(),
    ) {
        let k1 = pack_sync_key(a1, s1, i1);
        let k2 = pack_sync_key(a2, s2, i2);
        prop_assert_eq!(k1.cmp(&k2), (a1, s1, i1).cmp(&(a2, s2, i2)));
    }
}
