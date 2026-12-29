//! Property-based tests for `id_store::range` (`KEY_LEN`, `Key`, and `Id`).
//!
//! Covers the 72-byte sync-key shape `(author: [u8; 32], seq_be: [u8; 8], id: Id)`,
//! exact byte-layout round-trips, and lexicographic ordering equivalence
//! between packed `Key` byte slices and `(author, seq, id)` tuples.

use std::mem::size_of;

use id_store::range::{Id, KEY_LEN, Key};
use proptest::prelude::*;

fn pack_sync_key(author: [u8; 32], seq: u64, id: Id) -> Key {
    let mut key: Key = [0_u8; KEY_LEN];
    key[0..32].copy_from_slice(&author);
    key[32..40].copy_from_slice(&seq.to_be_bytes());
    key[40..72].copy_from_slice(&id);
    key
}

fn unpack_sync_key(key: &Key) -> ([u8; 32], u64, Id) {
    let mut author = [0_u8; 32];
    author.copy_from_slice(&key[0..32]);
    let mut seq_bytes = [0_u8; 8];
    seq_bytes.copy_from_slice(&key[32..40]);
    let mut id: Id = [0_u8; 32];
    id.copy_from_slice(&key[40..72]);
    (author, u64::from_be_bytes(seq_bytes), id)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn prop_sync_key_shape_and_pack_unpack_roundtrip(
        author in prop::array::uniform32(any::<u8>()),
        seq in any::<u64>(),
        id in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assert_eq!(KEY_LEN, 72);
        prop_assert_eq!(size_of::<Key>(), KEY_LEN);
        prop_assert_eq!(size_of::<Id>(), 32);

        let packed = pack_sync_key(author, seq, id);
        let (u_author, u_seq, u_id) = unpack_sync_key(&packed);
        prop_assert_eq!(u_author, author);
        prop_assert_eq!(u_seq, seq);
        prop_assert_eq!(u_id, id);
    }

    #[test]
    fn prop_sync_key_lexicographic_order_matches_tuple_order(
        author_a in prop::array::uniform32(any::<u8>()),
        seq_a in any::<u64>(),
        id_a in prop::array::uniform32(any::<u8>()),
        author_b in prop::array::uniform32(any::<u8>()),
        seq_b in any::<u64>(),
        id_b in prop::array::uniform32(any::<u8>()),
    ) {
        let key_a = pack_sync_key(author_a, seq_a, id_a);
        let key_b = pack_sync_key(author_b, seq_b, id_b);
        prop_assert_eq!(
            key_a.cmp(&key_b),
            (author_a, seq_a, id_a).cmp(&(author_b, seq_b, id_b))
        );
    }

    #[test]
    fn prop_same_author_big_endian_seq_monotonicity(
        author in prop::array::uniform32(any::<u8>()),
        seq_lo in any::<u64>(),
        seq_hi in any::<u64>(),
        id_a in prop::array::uniform32(any::<u8>()),
        id_b in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(seq_lo < seq_hi);
        let key_lo = pack_sync_key(author, seq_lo, id_a);
        let key_hi = pack_sync_key(author, seq_hi, id_b);
        prop_assert!(key_lo < key_hi);
    }
}
