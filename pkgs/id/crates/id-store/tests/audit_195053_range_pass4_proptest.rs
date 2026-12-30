//! Pass-4 property-based audit tests for `id_store::range` (run 195053).
//!
//! Refs #4405.
//!
//! Validates:
//! - Exact 72-byte `Key` layout (`author[32] || seq_be[8] || id[32]`),
//!   `KEY_LEN == 72`, `size_of::<Key>() == KEY_LEN`, and `size_of::<Id>() == 32`.
//! - Pack/unpack bijection and full total-order equivalence (antisymmetry,
//!   transitivity, and `Ord` agreement) with `(author, seq, id)`.
//! - Author-prefix range contiguity and big-endian sequence monotonicity
//!   across byte-boundary transitions (`255 -> 256`, `u32::MAX -> u32::MAX + 1`,
//!   and `u64::MAX`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::mem::size_of;

use id_store::range::{Id, KEY_LEN, Key};
use proptest::prelude::*;

fn pack_key(author: [u8; 32], seq: u64, id: Id) -> Key {
    let mut key: Key = [0u8; KEY_LEN];
    key[0..32].copy_from_slice(&author);
    key[32..40].copy_from_slice(&seq.to_be_bytes());
    key[40..72].copy_from_slice(&id);
    key
}

fn unpack_key(key: &Key) -> ([u8; 32], u64, Id) {
    let mut author = [0u8; 32];
    author.copy_from_slice(&key[0..32]);
    let mut seq_be = [0u8; 8];
    seq_be.copy_from_slice(&key[32..40]);
    let mut id: Id = [0u8; 32];
    id.copy_from_slice(&key[40..72]);
    (author, u64::from_be_bytes(seq_be), id)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `Key` and `Id` dimensions must match the 72-byte contract, pack/unpack
    /// must be bijective, and lexicographic byte ordering must satisfy total
    /// order axioms matching `(author, seq, id)`.
    #[test]
    fn prop_key_bijection_and_total_order_axioms(
        a1 in any::<[u8; 32]>(),
        s1 in any::<u64>(),
        i1 in any::<[u8; 32]>(),
        a2 in any::<[u8; 32]>(),
        s2 in any::<u64>(),
        i2 in any::<[u8; 32]>(),
        a3 in any::<[u8; 32]>(),
        s3 in any::<u64>(),
        i3 in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(KEY_LEN, 72);
        prop_assert_eq!(size_of::<Key>(), KEY_LEN);
        prop_assert_eq!(size_of::<Id>(), 32);

        let k1 = pack_key(a1, s1, i1);
        let k2 = pack_key(a2, s2, i2);
        let k3 = pack_key(a3, s3, i3);

        prop_assert_eq!(unpack_key(&k1), (a1, s1, i1));
        prop_assert_eq!(unpack_key(&k2), (a2, s2, i2));
        prop_assert_eq!(unpack_key(&k3), (a3, s3, i3));

        prop_assert_eq!(k1.cmp(&k2), (a1, s1, i1).cmp(&(a2, s2, i2)));
        prop_assert_eq!(k2.cmp(&k1), k1.cmp(&k2).reverse());

        if k1 <= k2 && k2 <= k3 {
            prop_assert!(k1 <= k3);
        }
    }

    /// Sorting mixed-author `Key`s must place every key for a given `author`
    /// contiguously inside `[pack(author, 0, 0), pack(author, u64::MAX, 0xFF)]`
    /// with non-decreasing sequence numbers across big-endian boundaries.
    #[test]
    fn prop_author_prefix_contiguity_and_big_endian_seq_boundaries(
        target_author in any::<[u8; 32]>(),
        other_author in any::<[u8; 32]>(),
        seqs in prop::collection::vec(
            prop_oneof![
                Just(0u64),
                Just(255u64),
                Just(256u64),
                Just(u32::MAX as u64),
                Just((u32::MAX as u64) + 1),
                Just(u64::MAX),
                any::<u64>(),
            ],
            2..=24,
        ),
        ids in prop::collection::vec(any::<[u8; 32]>(), 2..=24),
    ) {
        prop_assume!(target_author != other_author);

        let mut keys = Vec::new();
        for (idx, seq) in seqs.iter().enumerate() {
            let id = ids[idx % ids.len()];
            keys.push(pack_key(target_author, *seq, id));
            keys.push(pack_key(other_author, *seq, id));
        }
        keys.sort();

        let lo_bound = pack_key(target_author, 0, [0u8; 32]);
        let hi_bound = pack_key(target_author, u64::MAX, [0xFFu8; 32]);

        let in_range: Vec<Key> = keys
            .iter()
            .copied()
            .filter(|k| *k >= lo_bound && *k <= hi_bound)
            .collect();
        prop_assert_eq!(in_range.len(), seqs.len());

        // Verify contiguity in the sorted vector and non-decreasing seq order.
        let first_idx = keys.iter().position(|k| k[0..32] == target_author).unwrap();
        let last_idx = keys.iter().rposition(|k| k[0..32] == target_author).unwrap();
        prop_assert_eq!(last_idx - first_idx + 1, seqs.len());

        for pair in in_range.windows(2) {
            let (a0, s0, i0) = unpack_key(&pair[0]);
            let (a1, s1, i1) = unpack_key(&pair[1]);
            prop_assert_eq!(a0, target_author);
            prop_assert_eq!(a1, target_author);
            prop_assert!(s0 < s1 || (s0 == s1 && i0 <= i1));
        }
    }
}
