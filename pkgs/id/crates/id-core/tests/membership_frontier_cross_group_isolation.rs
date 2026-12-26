//! Integration tests pinning `id_core::membership::frontier::CausalIndex`
//! cross-group walk-through and per-group isolation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::frontier::CausalIndex;
use p2panda_core::Hash;

fn h(n: u8) -> Hash {
    Hash::digest([n])
}

#[test]
fn other_group_ops_are_walked_through_without_leaking_into_frontier() {
    let g = h(1);
    let other = h(2);
    let unseen = h(3);

    let mut index = CausalIndex::new();
    index.insert(h(10), vec![], Some(g)).unwrap();
    index.insert(h(20), vec![h(10)], Some(other)).unwrap();
    index.insert(h(30), vec![h(20)], None).unwrap();

    assert_eq!(index.frontier(&[h(30)], g).unwrap(), vec![h(10)]);
    assert_eq!(index.frontier(&[h(30)], other).unwrap(), vec![h(20)]);
    assert_eq!(
        index.frontier(&[h(30)], unseen).unwrap(),
        [] as [p2panda_core::Hash; 0]
    );
}

#[test]
fn interleaved_two_group_history_tracks_independent_frontiers() {
    let g1 = h(11);
    let g2 = h(22);
    let mut index = CausalIndex::new();
    index.insert(h(1), vec![], Some(g1)).unwrap();
    index.insert(h(2), vec![h(1)], Some(g2)).unwrap();
    index.insert(h(3), vec![h(2)], Some(g1)).unwrap();
    index.insert(h(4), vec![h(3)], Some(g2)).unwrap();

    assert_eq!(index.frontier(&[h(4)], g1).unwrap(), vec![h(3)]);
    assert_eq!(index.frontier(&[h(4)], g2).unwrap(), vec![h(4)]);
    assert_eq!(index.frontier(&[h(3)], g2).unwrap(), vec![h(2)]);
}
