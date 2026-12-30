//! `WANTS_PROTOCOL.md` vs `id_caps::membrane` drift-check contract tests.
//!
//! Pins the undocumented `id_caps::membrane` public contract (#21479 / IDEA-0545):
//! - `HandleId` sequential minting from `0` and `as_u64()`.
//! - `Boundary` (`Embed`, `Integrate`, `ExternalBridge`), `as_str()`,
//!   `is_in_process()`, `is_external()`, and `From<CompositionMode>`.
//! - `MembraneError` (`UnknownHandle`, `Revoked`), `handle_id()`, `code()`,
//!   `Display`, and `std::error::Error`.
//! - `Membrane` derivation tree, atomic transitive revocation, idempotence,
//!   anti-regrowth refusal, metadata retention after revocation, and
//!   `live_count() + revoked_count() == len()` conservation invariants.

use std::collections::BTreeSet;
use std::error::Error as StdError;

use id_caps::composition_purity::CompositionMode;
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use proptest::prelude::*;

#[test]
fn boundary_and_error_metadata_contracts_are_pinned() {
    assert_eq!(Boundary::Embed.as_str(), "embed");
    assert!(Boundary::Embed.is_in_process());
    assert!(!Boundary::Embed.is_external());

    assert_eq!(Boundary::Integrate.as_str(), "integrate");
    assert!(Boundary::Integrate.is_in_process());
    assert!(!Boundary::Integrate.is_external());

    assert_eq!(Boundary::ExternalBridge.as_str(), "external_bridge");
    assert!(!Boundary::ExternalBridge.is_in_process());
    assert!(Boundary::ExternalBridge.is_external());

    assert_eq!(Boundary::from(CompositionMode::Embed), Boundary::Embed);
    assert_eq!(
        Boundary::from(CompositionMode::Integrate),
        Boundary::Integrate
    );

    let unknown = MembraneError::UnknownHandle(HandleId(42));
    assert_eq!(unknown.handle_id(), HandleId(42));
    assert_eq!(unknown.code(), "unknown_handle");
    assert!(!format!("{unknown}").is_empty());
    let _: &dyn StdError = &unknown;

    let revoked = MembraneError::Revoked(HandleId(7));
    assert_eq!(revoked.handle_id(), HandleId(7));
    assert_eq!(revoked.code(), "revoked");
    assert!(!format!("{revoked}").is_empty());
    let _: &dyn StdError = &revoked;
}

#[test]
fn membrane_lifecycle_transitive_revocation_and_introspection() {
    let mut membrane = Membrane::new();
    assert!(membrane.is_empty());
    assert_eq!(membrane.len(), 0);
    assert_eq!(membrane.live_count(), 0);
    assert_eq!(membrane.revoked_count(), 0);

    let root = membrane.grant("world.enter");
    assert_eq!(root.as_u64(), 0);
    assert!(membrane.is_root(root));
    assert_eq!(membrane.parent(root), None);
    assert_eq!(membrane.boundary(root), None);
    assert_eq!(membrane.depth(root), Some(0));
    assert_eq!(membrane.capability(root), Some("world.enter"));

    let child = match membrane.derive(root, Boundary::Embed, "chat.say") {
        Ok(id) => id,
        Err(err) => {
            assert_eq!(format!("{err}"), "", "derive from live root must succeed");
            return;
        }
    };
    let grandchild = match membrane.derive(child, Boundary::ExternalBridge, "kv.get") {
        Ok(id) => id,
        Err(err) => {
            assert_eq!(format!("{err}"), "", "derive from live child must succeed");
            return;
        }
    };
    let sibling_root = membrane.grant("layout.self");

    assert_eq!(membrane.len(), 4);
    assert_eq!(membrane.live_count(), 4);
    assert_eq!(membrane.revoked_count(), 0);
    assert_eq!(membrane.depth(child), Some(1));
    assert_eq!(membrane.depth(grandchild), Some(2));
    assert_eq!(membrane.parent(child), Some(root));
    assert_eq!(membrane.parent(grandchild), Some(child));
    assert_eq!(membrane.boundary(child), Some(Boundary::Embed));
    assert_eq!(
        membrane.boundary(grandchild),
        Some(Boundary::ExternalBridge)
    );
    assert_eq!(membrane.children(root), BTreeSet::from([child]));
    assert_eq!(membrane.children(child), BTreeSet::from([grandchild]));

    let invalidated = match membrane.revoke(child) {
        Ok(set) => set,
        Err(err) => {
            assert_eq!(format!("{err}"), "", "revoke of minted handle must succeed");
            return;
        }
    };
    assert_eq!(invalidated, BTreeSet::from([child, grandchild]));
    assert_eq!(membrane.live_count(), 2);
    assert_eq!(membrane.revoked_count(), 2);
    assert_eq!(
        membrane.live_handles(),
        BTreeSet::from([root, sibling_root])
    );

    // Metadata stays queryable after revocation; liveness/derive fail closed.
    assert_eq!(membrane.capability(grandchild), Some("kv.get"));
    assert_eq!(
        membrane.boundary(grandchild),
        Some(Boundary::ExternalBridge)
    );
    assert_eq!(membrane.check(child), Err(MembraneError::Revoked(child)));
    assert_eq!(
        membrane.check(grandchild),
        Err(MembraneError::Revoked(grandchild))
    );
    assert_eq!(
        membrane.derive(grandchild, Boundary::Integrate, "ui"),
        Err(MembraneError::Revoked(grandchild))
    );

    // Second revoke is idempotent and returns empty set.
    assert_eq!(membrane.revoke(child), Ok(BTreeSet::new()));
    assert_eq!(membrane.revoke(grandchild), Ok(BTreeSet::new()));
}

fn boundary_from_tag(tag: u8) -> Boundary {
    match tag % 3 {
        0 => Boundary::Embed,
        1 => Boundary::Integrate,
        _ => Boundary::ExternalBridge,
    }
}

proptest! {
    #[test]
    fn prop_random_tree_revocation_is_transitive_idempotent_and_conserves_counts(
        steps in prop::collection::vec((any::<usize>(), any::<u8>(), any::<bool>()), 1..20),
        revoke_pick in any::<usize>(),
    ) {
        let mut membrane = Membrane::new();
        let mut minted = vec![membrane.grant("root.cap")];
        let mut parents: Vec<Option<usize>> = vec![None];

        for (parent_raw, btag, is_new_root) in steps {
            if is_new_root {
                let id = membrane.grant("extra.root");
                minted.push(id);
                parents.push(None);
            } else {
                let p_idx = parent_raw % minted.len();
                let parent_id = minted[p_idx];
                let child = match membrane.derive(parent_id, boundary_from_tag(btag), "derived.cap") {
                    Ok(id) => id,
                    Err(err) => return Err(TestCaseError::fail(format!("unexpected derive error: {err}"))),
                };
                minted.push(child);
                parents.push(Some(p_idx));
            }
        }

        let total = minted.len();
        prop_assert_eq!(membrane.len(), total);
        prop_assert_eq!(membrane.live_count(), total);
        prop_assert_eq!(membrane.revoked_count(), 0);

        let target_idx = revoke_pick % total;
        let target_id = minted[target_idx];

        // Compute expected subtree using the recorded parent pointers.
        let mut expected_dead = BTreeSet::new();
        for i in 0..total {
            let mut cur = Some(i);
            while let Some(node) = cur {
                if node == target_idx {
                    expected_dead.insert(minted[i]);
                    break;
                }
                cur = parents[node];
            }
        }

        let invalidated = match membrane.revoke(target_id) {
            Ok(set) => set,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected revoke error: {err}"))),
        };
        prop_assert_eq!(&invalidated, &expected_dead);
        prop_assert_eq!(membrane.revoked_count(), expected_dead.len());
        prop_assert_eq!(membrane.live_count() + membrane.revoked_count(), membrane.len());

        // Idempotence and anti-regrowth on every invalidated handle.
        prop_assert_eq!(membrane.revoke(target_id), Ok(BTreeSet::new()));
        for dead in &expected_dead {
            prop_assert!(!membrane.is_live(*dead));
            prop_assert_eq!(membrane.check(*dead), Err(MembraneError::Revoked(*dead)));
            prop_assert_eq!(
                membrane.derive(*dead, Boundary::Embed, "regrow"),
                Err(MembraneError::Revoked(*dead))
            );
        }
    }

    #[test]
    fn prop_unknown_handle_ids_always_fail_closed(
        minted_count in 0_u64..8_u64,
        offset in 0_u64..1000_u64,
    ) {
        let mut membrane = Membrane::new();
        for _ in 0..minted_count {
            let _ = membrane.grant("world.enter");
        }
        let ghost = HandleId(minted_count + offset);
        prop_assert!(!membrane.is_live(ghost));
        prop_assert!(!membrane.is_root(ghost));
        prop_assert_eq!(membrane.parent(ghost), None);
        prop_assert_eq!(membrane.boundary(ghost), None);
        prop_assert_eq!(membrane.depth(ghost), None);
        prop_assert_eq!(membrane.capability(ghost), None);
        prop_assert_eq!(membrane.check(ghost), Err(MembraneError::UnknownHandle(ghost)));
        prop_assert_eq!(membrane.revoke(ghost), Err(MembraneError::UnknownHandle(ghost)));
        prop_assert_eq!(
            membrane.derive(ghost, Boundary::ExternalBridge, "x"),
            Err(MembraneError::UnknownHandle(ghost))
        );
    }
}
