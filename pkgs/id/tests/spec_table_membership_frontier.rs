//! Spec-derived test table: Membership Auth-Frontier Causal Index (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/membership/frontier.rs` (P2.1).
//!
//! - `CausalIndex::insert` rejects duplicate IDs (`FrontierError::AlreadyIndexed`)
//!   and unknown `after` hashes (`FrontierError::UnknownEvent`).
//! - `CausalIndex::frontier(after, group)` returns the sorted, deduplicated,
//!   minimal set of maximal group operations for `group` in the causal past of
//!   `after`, walking transparently through non-auth events and operations of
//!   other groups.
//! - Unknown hashes in `frontier` return `FrontierError::UnknownEvent` rather
//!   than silently treating them as roots.
//! - Traversal is iterative, so deep chains of non-auth events do not overflow
//!   the call stack.
//!
//! Coverage statement: covers `FrontierError`, `CausalIndex::{new, contains,
//! insert, frontier}`, non-auth walk-through, cross-group isolation,
//! minimality pruning, concurrent maximal ordering, and deep-chain safety.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::frontier::{CausalIndex, FrontierError};
use p2panda_core::Hash;

fn h(n: u32) -> Hash {
    Hash::digest(n.to_le_bytes())
}

#[test]
fn insert_enforces_contains_already_indexed_and_unknown_parent() {
    let mut index = CausalIndex::new();
    let root = h(1);
    let missing = h(99);
    let g = h(1000);

    assert!(!index.contains(&root));
    index.insert(root, vec![], Some(g)).unwrap();
    assert!(index.contains(&root));

    assert_eq!(
        index.insert(root, vec![], Some(g)),
        Err(FrontierError::AlreadyIndexed(root))
    );
    assert_eq!(
        index.insert(h(2), vec![missing], None),
        Err(FrontierError::UnknownEvent(missing))
    );
    assert!(!index.contains(&h(2)));

    assert_eq!(
        index.frontier(&[missing], g),
        Err(FrontierError::UnknownEvent(missing))
    );
}

#[test]
fn frontier_walks_non_auth_and_other_group_hops_and_prunes_dominated_ops() {
    let mut index = CausalIndex::new();
    let g_a = h(100);
    let g_b = h(200);

    // 1 (G_A) -> 2 (non-auth) -> 3 (G_B) -> 4 (G_A) -> 5 (non-auth)
    index.insert(h(1), vec![], Some(g_a)).unwrap();
    index.insert(h(2), vec![h(1)], None).unwrap();
    index.insert(h(3), vec![h(2)], Some(g_b)).unwrap();
    index.insert(h(4), vec![h(3)], Some(g_a)).unwrap();
    index.insert(h(5), vec![h(4)], None).unwrap();

    // Non-auth and cross-group hops are walked through for G_A.
    assert_eq!(index.frontier(&[h(2)], g_a).unwrap(), vec![h(1)]);
    assert_eq!(index.frontier(&[h(3)], g_a).unwrap(), vec![h(1)]);
    // For G_B, 3 is the maximal op; 5 walks back through 4 (G_A) to 3 (G_B).
    assert_eq!(index.frontier(&[h(5)], g_b).unwrap(), vec![h(3)]);

    // Minimality: naming both h(1) and h(5) drops dominated h(1), keeping only h(4).
    assert_eq!(index.frontier(&[h(1), h(5)], g_a).unwrap(), vec![h(4)]);
    // Empty after yields empty frontier.
    assert_eq!(index.frontier(&[], g_a).unwrap(), Vec::<Hash>::new());
}

#[test]
fn concurrent_branches_return_sorted_deduped_maximal_set() {
    let mut index = CausalIndex::new();
    let g = h(300);

    // 1 (create) -> 2 (branch A) and 1 -> 3 (branch B); 4 (non-auth) merges 2 & 3.
    index.insert(h(1), vec![], Some(g)).unwrap();
    index.insert(h(2), vec![h(1)], Some(g)).unwrap();
    index.insert(h(3), vec![h(1)], Some(g)).unwrap();
    index.insert(h(4), vec![h(2), h(3)], None).unwrap();

    let mut expected = vec![h(2), h(3)];
    expected.sort();

    // Both branches are maximal; duplicate inputs and dominated root h(1) are pruned.
    assert_eq!(index.frontier(&[h(4)], g).unwrap(), expected);
    assert_eq!(
        index.frontier(&[h(3), h(2), h(2), h(1)], g).unwrap(),
        expected
    );
}

#[test]
fn deep_non_auth_chain_resolves_iteratively_without_stack_overflow() {
    let mut index = CausalIndex::new();
    let g = h(400);
    let root = h(1);
    index.insert(root, vec![], Some(g)).unwrap();

    let mut prev = root;
    for step in 2..=2_000u32 {
        let cur = h(step);
        index.insert(cur, vec![prev], None).unwrap();
        prev = cur;
    }

    assert_eq!(index.frontier(&[prev], g).unwrap(), vec![root]);
}
