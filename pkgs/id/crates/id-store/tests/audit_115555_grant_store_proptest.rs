#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based tests for `id_store::grant_store` (run 115555).
//!
//! Covers `GrantStore` save/load roundtrips, sorted `owners()` listing,
//! `ForeignRoot` rejection without mutating stored rows, atomic `update()`
//! rollback on refusal, and durability across `GrantStore::open` reopen.

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};
use id_store::grant_authority::identity_key;
use id_store::grant_store::{GRANT_STORE_FILE_NAME, GrantStore, GrantStoreError};
use proptest::prelude::*;
use tempfile::tempdir;

fn make_root_grant(id: &str, issuer: AuthorKey, reader: AuthorKey) -> Grant {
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
    #[test]
    fn prop_grant_store_save_load_roundtrip_and_sorted_owners(
        owner_a in any::<[u8; 32]>(),
        owner_b in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        grant_name in "[a-z][a-z0-9_-]{1,12}",
    ) {
        prop_assume!(owner_a != owner_b);
        let store = GrantStore::in_memory().unwrap();
        prop_assert_eq!(store.load(owner_a).unwrap(), GrantSet::new());

        let mut set_a = GrantSet::new();
        set_a.insert_root(make_root_grant(&grant_name, owner_a, reader)).unwrap();
        store.save(owner_a, &set_a).unwrap();

        let mut set_b = GrantSet::new();
        set_b.insert_root(make_root_grant(&grant_name, owner_b, reader)).unwrap();
        store.save(owner_b, &set_b).unwrap();

        prop_assert_eq!(store.load(owner_a).unwrap(), set_a);
        prop_assert_eq!(store.load(owner_b).unwrap(), set_b);

        let owners = store.owners().unwrap();
        let mut expected = vec![identity_key(owner_a), identity_key(owner_b)];
        expected.sort();
        prop_assert_eq!(owners, expected);
    }

    #[test]
    fn prop_grant_store_rejects_foreign_root_without_mutating_existing_row(
        owner in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
    ) {
        prop_assume!(owner != other);
        let store = GrantStore::in_memory().unwrap();

        let mut valid = GrantSet::new();
        valid.insert_root(make_root_grant("own-root", owner, reader)).unwrap();
        store.save(owner, &valid).unwrap();

        let mut foreign = GrantSet::new();
        foreign.insert_root(make_root_grant("foreign-root", other, reader)).unwrap();
        let err = store.save(owner, &foreign).unwrap_err();
        let matched = matches!(err, GrantStoreError::ForeignRoot { .. });
        prop_assert!(matched);

        // Existing stored row must remain untouched.
        prop_assert_eq!(store.load(owner).unwrap(), valid);
    }

    #[test]
    fn prop_grant_store_update_rolls_back_on_refusal_and_persists_on_reopen(
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        id1 in "[a-z]{3,8}",
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join(GRANT_STORE_FILE_NAME);
        let expected = {
            let store = GrantStore::open(&path).unwrap();
            let g1 = make_root_grant(&id1, owner, reader);
            store
                .update(owner, |set| {
                    set.insert_root(g1.clone())?;
                    Ok(())
                })
                .unwrap();

            // Duplicate grant ID causes GrantError -> update must roll back atomically.
            let refused = store.update(owner, |set| {
                set.insert_root(g1.clone())?;
                Ok(())
            });
            prop_assert!(matches!(refused, Err(GrantStoreError::Refused(_))));
            store.load(owner).unwrap()
        };

        let reopened = GrantStore::open(&path).unwrap();
        prop_assert_eq!(reopened.load(owner).unwrap(), expected);
    }
}
