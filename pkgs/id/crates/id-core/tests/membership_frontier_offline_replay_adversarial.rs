//! Offline-replay adversarial tests for `id_core::membership::frontier`.
//!
//! Exercises fail-closed `UnknownEvent` and `AlreadyIndexed` guards, cross-group
//! and non-auth hop traversal, minimal antichain frontier reduction over
//! concurrent forks and redundant `after` lists, topological insertion order
//! invariance, and iterative traversal over deep non-auth chains.

#![allow(clippy::expect_used)]

use id_core::membership::frontier::{CausalIndex, FrontierError};
use p2panda_core::Hash;

fn h(label: &[u8]) -> Hash {
    Hash::digest(label)
}

#[test]
fn offline_replay_causal_index_rejects_unknown_after_self_loop_and_duplicate_insert() {
    let mut index = CausalIndex::new();
    let missing = h(b"missing-parent");
    let child = h(b"child");
    let root = h(b"root");
    let group_g = h(b"group-g");

    // 1. Unknown parent in `after` fails closed without indexing `child`.
    assert_eq!(
        index.insert(child, vec![missing], Some(group_g)),
        Err(FrontierError::UnknownEvent(missing))
    );
    assert!(!index.contains(&child));

    // 2. Self-referential `after` fails closed (prevents self-loop).
    assert_eq!(
        index.insert(root, vec![root], Some(group_g)),
        Err(FrontierError::UnknownEvent(root))
    );
    assert!(!index.contains(&root));

    // 3. Valid root insert succeeds; re-inserting fails closed with AlreadyIndexed.
    index
        .insert(root, Vec::new(), Some(group_g))
        .expect("insert root");
    assert!(index.contains(&root));
    assert_eq!(
        index.insert(root, Vec::new(), None),
        Err(FrontierError::AlreadyIndexed(root))
    );

    // 4. Querying `frontier` with an unknown hash fails closed.
    assert_eq!(
        index.frontier(&[missing], group_g),
        Err(FrontierError::UnknownEvent(missing))
    );
}

#[test]
fn offline_replay_frontier_walks_through_non_auth_and_other_group_hops() {
    let mut index = CausalIndex::new();
    let group_g = h(b"group-g");
    let group_h = h(b"group-h");
    let group_k = h(b"group-k");

    let g1 = h(b"g1");
    let d1 = h(b"doc-1");
    let h1 = h(b"h1");
    let d2 = h(b"doc-2");

    index.insert(g1, Vec::new(), Some(group_g)).expect("g1");
    index.insert(d1, vec![g1], None).expect("d1");
    index.insert(h1, vec![d1], Some(group_h)).expect("h1");
    index.insert(d2, vec![h1], None).expect("d2");

    // Walking from d2 for group_g skips d2, h1 (different group), and d1 to find g1.
    assert_eq!(
        index.frontier(&[d2], group_g).expect("frontier G"),
        vec![g1]
    );
    // Walking from d2 for group_h stops at h1.
    assert_eq!(
        index.frontier(&[d2], group_h).expect("frontier H"),
        vec![h1]
    );
    // Unrelated group_k has an empty frontier.
    assert!(
        index
            .frontier(&[d2], group_k)
            .expect("frontier K")
            .is_empty()
    );
}

#[test]
fn offline_replay_frontier_drops_dominated_ancestors_and_keeps_concurrent_forks() {
    let mut index = CausalIndex::new();
    let group_g = h(b"group-g");

    let g1 = h(b"g1-create");
    let g2 = h(b"g2-branch-a");
    let g3 = h(b"g3-branch-b");
    let d1 = h(b"non-auth-bridge");
    let g4 = h(b"g4-branch-a-next");

    index.insert(g1, Vec::new(), Some(group_g)).expect("g1");
    index.insert(g2, vec![g1], Some(group_g)).expect("g2");
    index.insert(g3, vec![g1], Some(group_g)).expect("g3");
    index.insert(d1, vec![g2], None).expect("d1");
    index.insert(g4, vec![d1], Some(group_g)).expect("g4");

    let mut expected = vec![g3, g4];
    expected.sort();

    // Redundant dominated ancestors (g1, g2) and duplicates are dropped, leaving {g3, g4}.
    let f1 = index
        .frontier(&[g1, g2, g4, g3, g4], group_g)
        .expect("minimal frontier");
    assert_eq!(f1, expected);

    // Reversed input order yields the exact same sorted frontier.
    let f2 = index
        .frontier(&[g3, g4, g2, g1], group_g)
        .expect("reversed minimal frontier");
    assert_eq!(f2, expected);
}

#[test]
fn offline_replay_frontier_is_invariant_across_topological_insertion_orders() {
    let group_g = h(b"group-g");
    let g1 = h(b"root-g1");
    let g2 = h(b"fork-a");
    let g3 = h(b"fork-b");
    let d_merge = h(b"non-auth-merge");
    let g4 = h(b"post-merge-g4");

    let mut idx_a = CausalIndex::new();
    idx_a.insert(g1, Vec::new(), Some(group_g)).expect("a g1");
    idx_a.insert(g2, vec![g1], Some(group_g)).expect("a g2");
    idx_a.insert(g3, vec![g1], Some(group_g)).expect("a g3");
    idx_a.insert(d_merge, vec![g2, g3], None).expect("a merge");
    idx_a
        .insert(g4, vec![d_merge], Some(group_g))
        .expect("a g4");

    let mut idx_b = CausalIndex::new();
    idx_b.insert(g1, Vec::new(), Some(group_g)).expect("b g1");
    idx_b.insert(g3, vec![g1], Some(group_g)).expect("b g3");
    idx_b.insert(g2, vec![g1], Some(group_g)).expect("b g2");
    idx_b.insert(d_merge, vec![g3, g2], None).expect("b merge");
    idx_b
        .insert(g4, vec![d_merge], Some(group_g))
        .expect("b g4");

    assert_eq!(
        idx_a.frontier(&[d_merge], group_g).expect("a d_merge"),
        idx_b.frontier(&[d_merge], group_g).expect("b d_merge")
    );
    assert_eq!(
        idx_a.frontier(&[g4], group_g).expect("a g4"),
        idx_b.frontier(&[g4], group_g).expect("b g4")
    );
    assert_eq!(idx_a.frontier(&[g4], group_g).expect("g4"), vec![g4]);
}

#[test]
fn offline_replay_frontier_handles_deep_non_auth_chain_iteratively() {
    let mut index = CausalIndex::new();
    let group_g = h(b"group-deep");
    let root = h(b"deep-root");
    index.insert(root, Vec::new(), Some(group_g)).expect("root");

    let mut prev = root;
    for step in 0_u32..2_500 {
        let next = Hash::digest(step.to_be_bytes());
        index.insert(next, vec![prev], None).expect("chain hop");
        prev = next;
    }

    assert_eq!(
        index.frontier(&[prev], group_g).expect("deep frontier"),
        vec![root]
    );
}
