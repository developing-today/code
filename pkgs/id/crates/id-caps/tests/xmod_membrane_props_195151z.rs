//! Property-based tests for `id_caps::membrane` E-style capability membrane
//! revocation: mint order, graph geometry, transitive atomic subtree
//! revocation, monotonicity/idempotence, root isolation, unknown-handle
//! fail-closed refusals, and boundary predicates.
//!
//! Refs #21479, IDEA-0545.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::composition_purity::CompositionMode;
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum BuildOp {
    Grant(u8),
    Derive {
        parent_pick: usize,
        boundary: Boundary,
        cap_idx: u8,
    },
}

const CAP_POOL: [&str; 6] = [
    "world.enter",
    "chat.say",
    "time.now",
    "layout.self",
    "kv.get",
    "players",
];

fn boundary_strategy() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

fn build_op_strategy() -> impl Strategy<Value = BuildOp> {
    prop_oneof![
        (0u8..6).prop_map(BuildOp::Grant),
        (0usize..64, boundary_strategy(), 0u8..6).prop_map(|(parent_pick, boundary, cap_idx)| {
            BuildOp::Derive {
                parent_pick,
                boundary,
                cap_idx,
            }
        }),
    ]
}

fn cap_name(idx: u8) -> &'static str {
    CAP_POOL[usize::from(idx) % CAP_POOL.len()]
}

/// Pure reference model of the derivation forest used to verify transitive
/// subtree invalidation independently of `Membrane`'s internal traversal.
struct RefForest {
    parents: BTreeMap<HandleId, Option<HandleId>>,
    boundaries: BTreeMap<HandleId, Option<Boundary>>,
    caps: BTreeMap<HandleId, &'static str>,
    order: Vec<HandleId>,
}

impl RefForest {
    fn build(ops: &[BuildOp]) -> (Membrane, Self) {
        let mut membrane = Membrane::new();
        let mut forest = Self {
            parents: BTreeMap::new(),
            boundaries: BTreeMap::new(),
            caps: BTreeMap::new(),
            order: Vec::new(),
        };

        for op in ops {
            match op {
                BuildOp::Grant(cap_idx) => {
                    let cap = cap_name(*cap_idx);
                    let id = membrane.grant(cap);
                    forest.parents.insert(id, None);
                    forest.boundaries.insert(id, None);
                    forest.caps.insert(id, cap);
                    forest.order.push(id);
                }
                BuildOp::Derive {
                    parent_pick,
                    boundary,
                    cap_idx,
                } => {
                    if forest.order.is_empty() {
                        let cap = cap_name(*cap_idx);
                        let id = membrane.grant(cap);
                        forest.parents.insert(id, None);
                        forest.boundaries.insert(id, None);
                        forest.caps.insert(id, cap);
                        forest.order.push(id);
                    } else {
                        let parent = forest.order[*parent_pick % forest.order.len()];
                        let cap = cap_name(*cap_idx);
                        if let Ok(id) = membrane.derive(parent, *boundary, cap) {
                            forest.parents.insert(id, Some(parent));
                            forest.boundaries.insert(id, Some(*boundary));
                            forest.caps.insert(id, cap);
                            forest.order.push(id);
                        }
                    }
                }
            }
        }
        (membrane, forest)
    }

    fn descendants(&self, root: HandleId) -> BTreeSet<HandleId> {
        let mut result = BTreeSet::new();
        let mut stack = vec![root];
        while let Some(cur) = stack.pop() {
            if result.insert(cur) {
                for (&child, &parent) in &self.parents {
                    if parent == Some(cur) {
                        stack.push(child);
                    }
                }
            }
        }
        result
    }

    fn depth(&self, id: HandleId) -> usize {
        let mut hops = 0usize;
        let mut cur = id;
        while let Some(Some(parent)) = self.parents.get(&cur) {
            hops = hops.saturating_add(1);
            cur = *parent;
        }
        hops
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Mint order is strictly sequential from 0, and every handle's parent,
    /// root flag, boundary, capability, depth, and children set match the
    /// derivation forest.
    #[test]
    fn prop_membrane_mint_order_graph_shape_and_depth_invariants(
        ops in prop::collection::vec(build_op_strategy(), 1..=20),
    ) {
        let (membrane, forest) = RefForest::build(&ops);

        prop_assert!(!membrane.is_empty());
        prop_assert_eq!(membrane.len(), forest.order.len());
        prop_assert_eq!(membrane.live_count(), forest.order.len());
        prop_assert_eq!(membrane.revoked_count(), 0);
        prop_assert_eq!(membrane.live_handles().len(), forest.order.len());

        for (idx, &id) in forest.order.iter().enumerate() {
            prop_assert_eq!(id.as_u64(), idx as u64);
            prop_assert!(membrane.is_live(id));
            prop_assert_eq!(membrane.check(id), Ok(()));

            let expected_parent = forest.parents.get(&id).copied().flatten();
            prop_assert_eq!(membrane.parent(id), expected_parent);
            prop_assert_eq!(membrane.is_root(id), expected_parent.is_none());
            prop_assert_eq!(
                membrane.boundary(id),
                forest.boundaries.get(&id).copied().flatten(),
            );
            prop_assert_eq!(
                membrane.capability(id),
                forest.caps.get(&id).copied(),
            );
            prop_assert_eq!(membrane.depth(id), Some(forest.depth(id)));

            if let Some(parent) = expected_parent {
                prop_assert!(membrane.children(parent).contains(&id));
            }
        }
    }

    /// Revoking any handle atomically invalidates its exact transitive subtree,
    /// preserves metadata on revoked handles, leaves all non-descendants live,
    /// and maintains `live_count + revoked_count == len`.
    #[test]
    fn prop_membrane_transitive_atomic_subtree_revocation(
        ops in prop::collection::vec(build_op_strategy(), 1..=20),
        target_pick in 0usize..64,
    ) {
        let (mut membrane, forest) = RefForest::build(&ops);
        let target = forest.order[target_pick % forest.order.len()];
        let expected_subtree = forest.descendants(target);

        let invalidated = membrane.revoke(target);
        prop_assert_eq!(invalidated, Ok(expected_subtree.clone()));
        prop_assert_eq!(
            membrane.live_count() + membrane.revoked_count(),
            membrane.len(),
        );
        prop_assert_eq!(membrane.revoked_count(), expected_subtree.len());

        let live = membrane.live_handles();
        prop_assert_eq!(live.len(), membrane.live_count());

        for &id in &forest.order {
            if expected_subtree.contains(&id) {
                prop_assert!(!membrane.is_live(id));
                prop_assert_eq!(membrane.check(id), Err(MembraneError::Revoked(id)));
                prop_assert!(!live.contains(&id));
                // Metadata remains readable after revocation.
                prop_assert_eq!(membrane.capability(id), forest.caps.get(&id).copied());
                prop_assert_eq!(
                    membrane.boundary(id),
                    forest.boundaries.get(&id).copied().flatten(),
                );
            } else {
                prop_assert!(membrane.is_live(id));
                prop_assert_eq!(membrane.check(id), Ok(()));
                prop_assert!(live.contains(&id));
            }
        }
    }

    /// Revocation is monotone and idempotent: repeating revocation returns an
    /// empty set, live handles only shrink, and deriving from any revoked
    /// handle is refused without mutating the membrane.
    #[test]
    fn prop_membrane_monotonicity_idempotence_and_no_regrowth(
        ops in prop::collection::vec(build_op_strategy(), 1..=18),
        revoke_picks in prop::collection::vec(0usize..64, 1..=8),
        retry_boundary in boundary_strategy(),
        retry_cap in 0u8..6,
    ) {
        let (mut membrane, forest) = RefForest::build(&ops);
        let mut cumulative_revoked = BTreeSet::new();
        let mut prev_live = membrane.live_handles();

        for pick in revoke_picks {
            let target = forest.order[pick % forest.order.len()];
            let expected_new: BTreeSet<HandleId> = forest
                .descendants(target)
                .difference(&cumulative_revoked)
                .copied()
                .collect();

            let res = membrane.revoke(target);
            prop_assert_eq!(res, Ok(expected_new.clone()));
            cumulative_revoked.extend(expected_new);

            // Second immediate revoke of the same target is a no-op.
            prop_assert_eq!(membrane.revoke(target), Ok(BTreeSet::new()));

            // Live set shrinks monotonically.
            let now_live = membrane.live_handles();
            prop_assert!(now_live.is_subset(&prev_live));
            prev_live = now_live;

            // Dead subtrees cannot regrow via derive().
            let len_before = membrane.len();
            let regrow = membrane.derive(target, retry_boundary, cap_name(retry_cap));
            prop_assert_eq!(regrow, Err(MembraneError::Revoked(target)));
            prop_assert_eq!(membrane.len(), len_before);
        }
    }

    /// Independent root grants and their derived subtrees are completely
    /// isolated under revocation.
    #[test]
    fn prop_membrane_disjoint_roots_are_isolated(
        depth_a in 0usize..=6,
        depth_b in 0usize..=6,
        b_a in boundary_strategy(),
        b_b in boundary_strategy(),
    ) {
        let mut membrane = Membrane::new();
        let root_a = membrane.grant("world.enter");
        let mut tree_a = vec![root_a];
        let mut cur_a = root_a;
        for _ in 0..depth_a {
            if let Ok(next) = membrane.derive(cur_a, b_a, "chat.say") {
                tree_a.push(next);
                cur_a = next;
            }
        }

        let root_b = membrane.grant("layout.self");
        let mut tree_b = vec![root_b];
        let mut cur_b = root_b;
        for _ in 0..depth_b {
            if let Ok(next) = membrane.derive(cur_b, b_b, "time.now") {
                tree_b.push(next);
                cur_b = next;
            }
        }

        let expected_a: BTreeSet<HandleId> = tree_a.iter().copied().collect();
        let expected_b: BTreeSet<HandleId> = tree_b.iter().copied().collect();

        prop_assert_eq!(membrane.revoke(root_a), Ok(expected_a));
        prop_assert_eq!(membrane.live_handles(), expected_b);

        for &h in &tree_b {
            prop_assert!(membrane.is_live(h));
        }
        // Tree B can still derive new children after Tree A is destroyed.
        let extra = membrane.derive(cur_b, Boundary::ExternalBridge, "kv.get");
        prop_assert!(extra.is_ok());
    }

    /// Unknown handles fail closed across check, revoke, derive, and
    /// introspection helpers, and `MembraneError` accessors return stable
    /// machine-readable codes and non-empty display strings.
    #[test]
    fn prop_membrane_unknown_handles_fail_closed_and_error_codes(
        ops in prop::collection::vec(build_op_strategy(), 0..=10),
        ghost_offset in 0u64..=10_000,
        boundary in boundary_strategy(),
    ) {
        let (mut membrane, _forest) = RefForest::build(&ops);
        let ghost = HandleId((membrane.len() as u64).saturating_add(ghost_offset));

        prop_assert_eq!(membrane.check(ghost), Err(MembraneError::UnknownHandle(ghost)));
        prop_assert_eq!(membrane.revoke(ghost), Err(MembraneError::UnknownHandle(ghost)));
        prop_assert_eq!(
            membrane.derive(ghost, boundary, "time.now"),
            Err(MembraneError::UnknownHandle(ghost)),
        );
        prop_assert!(!membrane.is_live(ghost));
        prop_assert!(!membrane.is_root(ghost));
        prop_assert_eq!(membrane.parent(ghost), None);
        prop_assert_eq!(membrane.boundary(ghost), None);
        prop_assert_eq!(membrane.capability(ghost), None);
        prop_assert_eq!(membrane.depth(ghost), None);
        prop_assert!(membrane.children(ghost).is_empty());

        let err_unknown = MembraneError::UnknownHandle(ghost);
        prop_assert_eq!(err_unknown.handle_id(), ghost);
        prop_assert_eq!(err_unknown.code(), "unknown_handle");
        prop_assert!(!err_unknown.to_string().is_empty());

        let err_revoked = MembraneError::Revoked(ghost);
        prop_assert_eq!(err_revoked.handle_id(), ghost);
        prop_assert_eq!(err_revoked.code(), "revoked");
        prop_assert!(!err_revoked.to_string().is_empty());
    }

    /// `Boundary` partitions cleanly into in-process vs external, exposes
    /// non-empty lowercase ASCII names, and converts faithfully from
    /// `CompositionMode`.
    #[test]
    fn prop_boundary_predicates_and_composition_mode_conversion(
        boundary in boundary_strategy(),
    ) {
        prop_assert_ne!(boundary.is_in_process(), boundary.is_external());
        let label = boundary.as_str();
        prop_assert!(!label.is_empty());
        prop_assert!(label.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));

        prop_assert_eq!(Boundary::from(CompositionMode::Embed), Boundary::Embed);
        prop_assert_eq!(
            Boundary::from(CompositionMode::Integrate),
            Boundary::Integrate,
        );
    }
}
