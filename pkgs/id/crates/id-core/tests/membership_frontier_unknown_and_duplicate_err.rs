//! Integration tests pinning `id_core::membership::frontier::FrontierError`
//! variants, non-mutating error semantics, and Display strings.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::frontier::{CausalIndex, FrontierError};
use p2panda_core::Hash;

fn h(n: u8) -> Hash {
    Hash::digest([n])
}

#[test]
fn insert_and_frontier_reject_unknown_events_without_mutating() {
    let g = h(1);
    let mut index = CausalIndex::new();
    index.insert(h(10), vec![], Some(g)).unwrap();

    let err = index
        .insert(h(11), vec![h(10), h(99)], Some(g))
        .unwrap_err();
    assert_eq!(err, FrontierError::UnknownEvent(h(99)));
    assert!(!index.contains(&h(11)));
    assert!(err.to_string().contains("not in the causal index"));

    let ferr = index.frontier(&[h(10), h(88)], g).unwrap_err();
    assert_eq!(ferr, FrontierError::UnknownEvent(h(88)));
}

#[test]
fn duplicate_insert_returns_already_indexed() {
    let g = h(1);
    let mut index = CausalIndex::new();
    index.insert(h(10), vec![], Some(g)).unwrap();

    let err = index.insert(h(10), vec![], None).unwrap_err();
    assert_eq!(err, FrontierError::AlreadyIndexed(h(10)));
    assert!(err.to_string().contains("already in the causal index"));
    // Original graph_group entry remains intact.
    assert_eq!(index.frontier(&[h(10)], g).unwrap(), vec![h(10)]);
}
