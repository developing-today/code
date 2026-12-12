//! Integration tests pinning `id_core::membership::frontier::CausalIndex`
//! concurrent operations and diamond convergence deduplication.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::frontier::CausalIndex;
use p2panda_core::Hash;

fn h(n: u8) -> Hash {
    Hash::digest([n])
}

#[test]
fn concurrent_group_ops_are_kept_in_sorted_order() {
    let g = h(1);
    let mut index = CausalIndex::new();
    index.insert(h(10), vec![], Some(g)).unwrap();
    index.insert(h(20), vec![h(10)], Some(g)).unwrap();
    index.insert(h(30), vec![h(10)], Some(g)).unwrap();

    let mut expected = vec![h(20), h(30)];
    expected.sort();

    assert_eq!(index.frontier(&[h(20), h(30)], g).unwrap(), expected);
    assert_eq!(index.frontier(&[h(30), h(20)], g).unwrap(), expected);
}

#[test]
fn diamond_non_auth_merge_deduplicates_and_subsequent_auth_dominates() {
    let g = h(3);
    let mut index = CausalIndex::new();
    index.insert(h(1), vec![], Some(g)).unwrap();
    index.insert(h(2), vec![h(1)], Some(g)).unwrap();
    index.insert(h(3), vec![h(1)], Some(g)).unwrap();
    index.insert(h(4), vec![h(2), h(3)], None).unwrap();

    let mut pair = vec![h(2), h(3)];
    pair.sort();
    assert_eq!(index.frontier(&[h(4)], g).unwrap(), pair);

    index.insert(h(5), vec![h(4)], Some(g)).unwrap();
    assert_eq!(index.frontier(&[h(5), h(2), h(1)], g).unwrap(), vec![h(5)]);
}
