//! Property-based tests for `id_store::grant_store` (Refs #14790, #22244, #4405, #20785).
//!
//! Validates durable selective-sharing grant storage invariants:
//! - Save/load round-trips across multiple arbitrary owners and sorted `owners()` listing.
//! - Atomic refusal of foreign root grants (`GrantStoreError::ForeignRoot`) without mutating
//!   an owner's existing stored grant set.
//! - Persistence across on-disk `GrantStore::open` drop/reopen cycles and rollback on refused updates.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};
use id_store::grant_authority::identity_key;
use id_store::grant_store::{GRANT_STORE_FILE_NAME, GrantStore, GrantStoreError};
use proptest::prelude::*;

fn root_grant(id: &str, issuer: AuthorKey, reader: AuthorKey) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: identity_key(issuer),
        subject: Subject::Identity(identity_key(reader)),
        scopes: BTreeSet::from([Scope::Object("aa".repeat(32))]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn save_load_and_sorted_owners_invariants(
        owner_seeds in prop::collection::btree_set(1u8..=250u8, 1..8),
        grant_count in 1usize..5,
    ) {
        let store = GrantStore::in_memory().unwrap();
        let mut expected_owners = BTreeSet::new();

        for &seed in &owner_seeds {
            let owner = [seed; 32];
            let reader = [seed.wrapping_add(1); 32];
            let mut set = GrantSet::new();
            for idx in 0..grant_count {
                set.insert_root(root_grant(&format!("g-{seed}-{idx}"), owner, reader))
                    .unwrap();
            }
            store.save(owner, &set).unwrap();
            prop_assert_eq!(store.load(owner).unwrap(), set);
            expected_owners.insert(identity_key(owner));
        }

        // Unstored owner always yields the empty GrantSet.
        prop_assert_eq!(store.load([255u8; 32]).unwrap(), GrantSet::new());

        // owners() returns identity keys in deterministic ascending order.
        let expected_vec: Vec<String> = expected_owners.into_iter().collect();
        prop_assert_eq!(store.owners().unwrap(), expected_vec);
    }

    #[test]
    fn foreign_root_refused_without_mutating_existing_row(
        owner_seed in 1u8..=200u8,
        foreign_offset in 1u8..=50u8,
        grant_name in "[a-z0-9_-]{1,16}",
    ) {
        let owner = [owner_seed; 32];
        let foreign = [owner_seed.wrapping_add(foreign_offset); 32];
        let reader = [251u8; 32];

        let store = GrantStore::in_memory().unwrap();
        let mut initial = GrantSet::new();
        initial
            .insert_root(root_grant(&format!("own-{grant_name}"), owner, reader))
            .unwrap();
        store.save(owner, &initial).unwrap();

        // Attempting to save a set containing a foreign root fails and preserves `initial`.
        let mut bad_set = initial.clone();
        bad_set
            .insert_root(root_grant(&format!("for-{grant_name}"), foreign, reader))
            .unwrap();
        prop_assert!(matches!(
            store.save(owner, &bad_set),
            Err(GrantStoreError::ForeignRoot { .. })
        ), "expected ForeignRoot");
        prop_assert_eq!(store.load(owner).unwrap(), initial.clone());

        // Same invariant through `update`.
        let err = store.update(owner, |set| {
            set.insert_root(root_grant(&format!("upd-{grant_name}"), foreign, reader))
        });
        prop_assert!(matches!(err, Err(GrantStoreError::ForeignRoot { .. })), "expected ForeignRoot");
        prop_assert_eq!(store.load(owner).unwrap(), initial);
    }
}

#[test]
fn reopen_persistence_and_duplicate_grant_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(GRANT_STORE_FILE_NAME);
    let owner = [10u8; 32];
    let reader = [11u8; 32];

    let saved = {
        let store = GrantStore::open(&path).unwrap();
        store
            .update(owner, |set| {
                set.insert_root(root_grant("root-1", owner, reader))?;
                Ok(())
            })
            .unwrap();

        // Inserting a duplicate GrantId is refused by the grants model and rolls back atomically.
        let dup_err = store.update(owner, |set| {
            set.insert_root(root_grant("root-1", owner, reader))
        });
        assert!(matches!(dup_err, Err(GrantStoreError::Refused(_))));

        store.load(owner).unwrap()
    };

    let reopened = GrantStore::open(&path).unwrap();
    assert_eq!(reopened.load(owner).unwrap(), saved);
}
