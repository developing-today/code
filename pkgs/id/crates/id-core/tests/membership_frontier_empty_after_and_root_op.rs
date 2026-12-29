//! Integration tests pinning `id_core::membership::frontier::CausalIndex`
//! empty `after` slices and root event handling.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::frontier::CausalIndex;
use p2panda_core::Hash;

fn h(n: u8) -> Hash {
    Hash::digest([n])
}

#[test]
fn empty_after_and_non_auth_root_return_empty_frontier() {
    let g = h(1);
    let mut index = CausalIndex::new();
    assert_eq!(
        index.frontier(&[], g).unwrap(),
        [] as [p2panda_core::Hash; 0]
    );

    index.insert(h(10), vec![], None).unwrap();
    index.insert(h(11), vec![h(10)], None).unwrap();
    assert_eq!(
        index.frontier(&[h(10)], g).unwrap(),
        [] as [p2panda_core::Hash; 0]
    );
    assert_eq!(
        index.frontier(&[h(11)], g).unwrap(),
        [] as [p2panda_core::Hash; 0]
    );
}

#[test]
fn root_auth_event_is_its_own_frontier_candidate() {
    let g = h(7);
    let mut index = CausalIndex::new();
    index.insert(h(20), vec![], Some(g)).unwrap();
    assert_eq!(index.frontier(&[h(20)], g).unwrap(), vec![h(20)]);
}
