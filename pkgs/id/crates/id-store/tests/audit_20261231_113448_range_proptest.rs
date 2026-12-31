//! Property-based audit tests for `id_store::range` (Pass 5 Batch 10).
//!
//! Covers the range-sync key and ID shapes (#4405):
//! - `KEY_LEN == 72` (`32 + 8 + 32`) and exact sizes of `Key` and `Id`
//! - Lossless `(author, seq_be, id)` packing/unpacking into `Key`
//! - Lexicographic `[u8; 72]` ordering equivalence with tuple `(author, seq, id)` order
//! - Prefix isolation by author and sequence monotonicity within an author

use std::cmp::Ordering;
use std::mem::size_of;

use proptest::prelude::*;

use id_store::range::{Id, KEY_LEN, Key};

fn pack_key(author: [u8; 32], seq: u64, id: Id) -> Key {
    let mut key = [0_u8; KEY_LEN];
    key[0..32].copy_from_slice(&author);
    key[32..40].copy_from_slice(&seq.to_be_bytes());
    key[40..72].copy_from_slice(&id);
    key
}

fn unpack_key(key: &Key) -> Result<([u8; 32], u64, Id), TestCaseError> {
    let author: [u8; 32] = key[0..32]
        .try_into()
        .map_err(|err| TestCaseError::fail(format!("author slice: {err}")))?;
    let seq_bytes: [u8; 8] = key[32..40]
        .try_into()
        .map_err(|err| TestCaseError::fail(format!("seq slice: {err}")))?;
    let id: Id = key[40..72]
        .try_into()
        .map_err(|err| TestCaseError::fail(format!("id slice: {err}")))?;
    Ok((author, u64::from_be_bytes(seq_bytes), id))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn range_key_len_and_layout_roundtrip(
        author in any::<[u8; 32]>(),
        seq in any::<u64>(),
        id in any::<Id>(),
    ) {
        prop_assert_eq!(KEY_LEN, 72);
        prop_assert_eq!(size_of::<Key>(), KEY_LEN);
        prop_assert_eq!(size_of::<Id>(), 32);

        let key = pack_key(author, seq, id);
        let (dec_author, dec_seq, dec_id) = unpack_key(&key)?;
        prop_assert_eq!(dec_author, author);
        prop_assert_eq!(dec_seq, seq);
        prop_assert_eq!(dec_id, id);
    }

    #[test]
    fn range_key_lexicographic_order_matches_tuple_order(
        author_a in any::<[u8; 32]>(),
        seq_a in any::<u64>(),
        id_a in any::<Id>(),
        author_b in any::<[u8; 32]>(),
        seq_b in any::<u64>(),
        id_b in any::<Id>(),
    ) {
        let key_a = pack_key(author_a, seq_a, id_a);
        let key_b = pack_key(author_b, seq_b, id_b);
        let tuple_ord = (author_a, seq_a, id_a).cmp(&(author_b, seq_b, id_b));
        prop_assert_eq!(key_a.cmp(&key_b), tuple_ord);
    }

    #[test]
    fn range_key_prefix_isolation_and_seq_monotonicity(
        author_a in any::<[u8; 32]>(),
        author_b in any::<[u8; 32]>(),
        seq_lo in any::<u64>(),
        seq_hi in any::<u64>(),
        id_a in any::<Id>(),
        id_b in any::<Id>(),
    ) {
        if author_a < author_b {
            let max_a = pack_key(author_a, u64::MAX, [0xFF; 32]);
            let min_b = pack_key(author_b, 0, [0x00; 32]);
            prop_assert_eq!(max_a.cmp(&min_b), Ordering::Less);
        }

        if seq_lo < seq_hi {
            let lo = pack_key(author_a, seq_lo, [0xFF; 32]);
            let hi = pack_key(author_a, seq_hi, [0x00; 32]);
            prop_assert_eq!(lo.cmp(&hi), Ordering::Less);
        }

        let same_a = pack_key(author_a, seq_lo, id_a);
        let same_b = pack_key(author_a, seq_lo, id_b);
        prop_assert_eq!(same_a.cmp(&same_b), id_a.cmp(&id_b));
    }
}
