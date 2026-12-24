//! Integration tests pinning `id_core::membership::frontier::CausalIndex`
//! memoisation stability and duplicate `after` deduplication.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::frontier::CausalIndex;
use p2panda_core::Hash;

fn h(n: u8) -> Hash {
    Hash::digest([n])
}

#[test]
fn repeated_queries_and_duplicate_after_entries_are_deterministic() {
    let g = h(5);
    let mut index = CausalIndex::new();
    index.insert(h(1), vec![], Some(g)).unwrap();
    index.insert(h(2), vec![h(1)], Some(g)).unwrap();
    index.insert(h(3), vec![h(1)], Some(g)).unwrap();
    index.insert(h(4), vec![h(2), h(2)], None).unwrap();

    let first = index.frontier(&[h(4), h(4), h(3)], g).unwrap();
    let second = index.frontier(&[h(3), h(4)], g).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.len(), 2);

    // Extending the DAG after memoisation preserves earlier memo entries and updates new tips.
    index.insert(h(5), vec![h(4), h(3)], Some(g)).unwrap();
    assert_eq!(index.frontier(&[h(4)], g).unwrap(), vec![h(2)]);
    assert_eq!(index.frontier(&[h(5)], g).unwrap(), vec![h(5)]);
}
