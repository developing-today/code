#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_caps::membrane`.
//!
//! Verifies handle mint ordering, boundary/capability preservation across
//! revocation, exact transitive subtree invalidation, revocation idempotence
//! and monotonicity, refusal to regrow dead subtrees, fail-closed unknown
//! handle errors, and `CompositionMode -> Boundary` conversion.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::composition_purity::CompositionMode;
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use proptest::prelude::*;

fn arb_boundary() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

fn arb_cap() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("world.enter".to_string()),
        Just("chat.say".to_string()),
        Just("layout.self".to_string()),
        Just("mcp.call".to_string()),
        Just("storage.read".to_string()),
        Just(String::new()),
    ]
}

#[derive(Clone, Debug)]
enum Op {
    Grant(String),
    Derive {
        parent_idx: usize,
        boundary: Boundary,
        cap: String,
    },
    Revoke(usize),
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        arb_cap().prop_map(Op::Grant),
        (0usize..24, arb_boundary(), arb_cap()).prop_map(|(parent_idx, boundary, cap)| {
            Op::Derive {
                parent_idx,
                boundary,
                cap,
            }
        }),
        (0usize..24).prop_map(Op::Revoke),
    ]
}

fn collect_subtree(
    parents: &BTreeMap<HandleId, Option<HandleId>>,
    root: HandleId,
) -> BTreeSet<HandleId> {
    let mut subtree = BTreeSet::new();
    let mut stack = vec![root];
    while let Some(curr) = stack.pop() {
        if subtree.insert(curr) {
            for (&child, &parent) in parents {
                if parent == Some(curr) {
                    stack.push(child);
                }
            }
        }
    }
    subtree
}

proptest! {
    #[test]
    fn random_membrane_traces_preserve_transitive_monotonic_revocation(
        ops in prop::collection::vec(arb_op(), 1..40),
    ) {
        let mut membrane = Membrane::new();
        let mut minted: Vec<HandleId> = Vec::new();
        let mut parents: BTreeMap<HandleId, Option<HandleId>> = BTreeMap::new();
        let mut caps: BTreeMap<HandleId, String> = BTreeMap::new();
        let mut boundaries: BTreeMap<HandleId, Option<Boundary>> = BTreeMap::new();
        let mut model_revoked: BTreeSet<HandleId> = BTreeSet::new();

        for op in ops {
            let prev_revoked = model_revoked.clone();
            match op {
                Op::Grant(cap) => {
                    let expected_id = HandleId(minted.len() as u64);
                    let id = membrane.grant(&cap);
                    prop_assert_eq!(id, expected_id);
                    minted.push(id);
                    parents.insert(id, None);
                    caps.insert(id, cap);
                    boundaries.insert(id, None);
                }
                Op::Derive {
                    parent_idx,
                    boundary,
                    cap,
                } => {
                    if minted.is_empty() {
                        let ghost = HandleId(parent_idx as u64);
                        prop_assert_eq!(
                            membrane.derive(ghost, boundary, &cap),
                            Err(MembraneError::UnknownHandle(ghost))
                        );
                    } else {
                        let parent = minted[parent_idx % minted.len()];
                        if model_revoked.contains(&parent) {
                            prop_assert_eq!(
                                membrane.derive(parent, boundary, &cap),
                                Err(MembraneError::Revoked(parent))
                            );
                        } else {
                            let expected_id = HandleId(minted.len() as u64);
                            let res = membrane.derive(parent, boundary, &cap);
                            prop_assert_eq!(res, Ok(expected_id));
                            minted.push(expected_id);
                            parents.insert(expected_id, Some(parent));
                            caps.insert(expected_id, cap);
                            boundaries.insert(expected_id, Some(boundary));
                        }
                    }
                }
                Op::Revoke(target_idx) => {
                    if minted.is_empty() {
                        let ghost = HandleId(target_idx as u64);
                        prop_assert_eq!(
                            membrane.revoke(ghost),
                            Err(MembraneError::UnknownHandle(ghost))
                        );
                    } else {
                        let target = minted[target_idx % minted.len()];
                        let subtree = collect_subtree(&parents, target);
                        let expected_newly_invalidated: BTreeSet<HandleId> = subtree
                            .difference(&model_revoked)
                            .copied()
                            .collect();
                        let res = membrane.revoke(target);
                        prop_assert_eq!(res, Ok(expected_newly_invalidated.clone()));
                        model_revoked.extend(expected_newly_invalidated);

                        // Second revoke is always idempotent with an empty delta.
                        prop_assert_eq!(membrane.revoke(target), Ok(BTreeSet::new()));
                    }
                }
            }

            // Revocation monotonicity: previously revoked handles stay revoked.
            prop_assert!(prev_revoked.is_subset(&model_revoked));

            let expected_live: BTreeSet<HandleId> = minted
                .iter()
                .copied()
                .filter(|id| !model_revoked.contains(id))
                .collect();
            prop_assert_eq!(membrane.live_handles(), expected_live);

            for &id in &minted {
                let live = !model_revoked.contains(&id);
                prop_assert_eq!(membrane.is_live(id), live);
                if live {
                    prop_assert_eq!(membrane.check(id), Ok(()));
                } else {
                    prop_assert_eq!(membrane.check(id), Err(MembraneError::Revoked(id)));
                }
                // Metadata remains intact even after revocation.
                prop_assert_eq!(membrane.capability(id), caps.get(&id).map(String::as_str));
                prop_assert_eq!(membrane.boundary(id), boundaries.get(&id).copied().flatten());
            }
        }
    }

    #[test]
    fn unknown_handles_fail_closed_across_all_queries(
        roots in prop::collection::vec(arb_cap(), 0..8),
        extra_offset in 0u64..1000,
    ) {
        let mut membrane = Membrane::new();
        for cap in &roots {
            membrane.grant(cap);
        }
        let ghost = HandleId((roots.len() as u64).saturating_add(extra_offset));

        prop_assert!(!membrane.is_live(ghost));
        prop_assert_eq!(membrane.check(ghost), Err(MembraneError::UnknownHandle(ghost)));
        prop_assert_eq!(membrane.revoke(ghost), Err(MembraneError::UnknownHandle(ghost)));
        prop_assert_eq!(
            membrane.derive(ghost, Boundary::ExternalBridge, "x"),
            Err(MembraneError::UnknownHandle(ghost))
        );
        prop_assert_eq!(membrane.capability(ghost), None);
        prop_assert_eq!(membrane.boundary(ghost), None);

        let err_msg = MembraneError::UnknownHandle(ghost).to_string();
        prop_assert!(err_msg.contains(&ghost.0.to_string()));
        let revoked_msg = MembraneError::Revoked(ghost).to_string();
        prop_assert!(revoked_msg.contains(&ghost.0.to_string()));
    }

    #[test]
    fn composition_mode_converts_into_in_process_boundaries(
        is_embed in any::<bool>(),
        root_cap in arb_cap(),
        child_cap in arb_cap(),
    ) {
        let mode = if is_embed {
            CompositionMode::Embed
        } else {
            CompositionMode::Integrate
        };
        let boundary = Boundary::from(mode);
        let expected = if is_embed {
            Boundary::Embed
        } else {
            Boundary::Integrate
        };
        prop_assert_eq!(boundary, expected);

        let mut membrane = Membrane::new();
        let root = membrane.grant(&root_cap);
        let derived = membrane.derive(root, boundary, &child_cap);
        prop_assert_eq!(derived, Ok(HandleId(1)));
        prop_assert_eq!(membrane.boundary(root), None);
        prop_assert_eq!(membrane.boundary(HandleId(1)), Some(expected));
        prop_assert_eq!(membrane.capability(HandleId(1)), Some(child_cap.as_str()));
    }
}
