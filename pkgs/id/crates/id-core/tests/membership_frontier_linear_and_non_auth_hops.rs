// ABI.md drift audit (2027-01-02T15:09:12Z, base 284e00a3bab9): pure-Rust integration
// test for id_core::membership::frontier::CausalIndex (linear auth chains, non-auth
// hop walk-through, minimal dominance). Contains zero C/Roc FFI or ABI symbols;
// no ABI.md drift detected. Refs #20792
//! Integration tests pinning `id_core::membership::frontier::CausalIndex`
//! linear auth chains, non-auth hop walk-through, and minimal dominance.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::frontier::CausalIndex;
use p2panda_core::Hash;

fn h(n: u8) -> Hash {
    Hash::digest([n])
}

#[test]
fn linear_auth_chain_selects_latest_operation_only() {
    let g = h(1);
    let mut index = CausalIndex::new();
    assert!(!index.contains(&h(10)));

    index.insert(h(10), vec![], Some(g)).unwrap();
    index.insert(h(11), vec![h(10)], Some(g)).unwrap();
    index.insert(h(12), vec![h(11)], Some(g)).unwrap();

    assert!(index.contains(&h(10)));
    assert!(index.contains(&h(12)));
    assert_eq!(index.frontier(&[h(10)], g).unwrap(), vec![h(10)]);
    assert_eq!(index.frontier(&[h(11)], g).unwrap(), vec![h(11)]);
    assert_eq!(index.frontier(&[h(12)], g).unwrap(), vec![h(12)]);
}

#[test]
fn non_auth_hops_walk_through_and_drop_dominated_ancestors() {
    let g = h(2);
    let mut index = CausalIndex::new();
    index.insert(h(1), vec![], Some(g)).unwrap();
    index.insert(h(2), vec![h(1)], None).unwrap();
    index.insert(h(3), vec![h(2)], None).unwrap();
    index.insert(h(4), vec![h(3)], Some(g)).unwrap();
    index.insert(h(5), vec![h(4)], None).unwrap();

    assert_eq!(index.frontier(&[h(3)], g).unwrap(), vec![h(1)]);
    assert_eq!(index.frontier(&[h(5)], g).unwrap(), vec![h(4)]);
    // Naming both an ancestor and a descendant collapses to the maximal op.
    assert_eq!(index.frontier(&[h(1), h(5)], g).unwrap(), vec![h(4)]);
}
