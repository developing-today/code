//! ABI.md boundary audit (Run 252, `2027-01-01T17:28:07Z` / `2027-01-01T11:28:07-0600`).
//!
//! This Rust property-based test exercises `id_store` grant storage purely on
//! the native host side and does not export or call any Wasm32 guest symbols
//! (`plaza_*` in `pkgs/id/examples/roc-world/ABI.md` or `web_*` in
//! `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native stdio ABI
//! (`roc_init`, `roc_update`, `roc_view` in `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::grant_store` covering multi-owner
//! isolation, atomic `update` rollback on refused changes, foreign-root
//! rejection, and durable persistence across `redb` reopen cycles.

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};
use id_store::grant_authority::identity_key;
use id_store::grant_store::{GRANT_STORE_FILE_NAME, GrantStore, GrantStoreError};
use proptest::prelude::*;
use tempfile::tempdir;

fn make_root_grant(name: &str, issuer: AuthorKey, reader: AuthorKey, object_hex: &str) -> Grant {
    Grant {
        id: GrantId(name.to_owned()),
        issuer: identity_key(issuer),
        subject: Subject::Identity(identity_key(reader)),
        scopes: BTreeSet::from([Scope::Object(object_hex.to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn multi_owner_save_load_and_sorted_owners_survive_reopen(
        owner_a in prop::array::uniform32(any::<u8>()),
        owner_b in prop::array::uniform32(any::<u8>()),
        reader in prop::array::uniform32(any::<u8>()),
        obj_a in prop::array::uniform32(any::<u8>()),
        obj_b in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(owner_a != owner_b);
        let dir = tempdir().unwrap();
        let path = dir.path().join(GRANT_STORE_FILE_NAME);

        let expected_a;
        let expected_b;
        {
            let store = GrantStore::open(&path).unwrap();
            prop_assert_eq!(store.load(owner_a).unwrap(), GrantSet::new());

            let g_a = make_root_grant("grant-a", owner_a, reader, &hex::encode(obj_a));
            let g_b = make_root_grant("grant-b", owner_b, reader, &hex::encode(obj_b));

            store.update(owner_a, |set| set.insert_root(g_a)).unwrap();
            store.update(owner_b, |set| set.insert_root(g_b)).unwrap();

            expected_a = store.load(owner_a).unwrap();
            expected_b = store.load(owner_b).unwrap();
        }

        let reopened = GrantStore::open(&path).unwrap();
        prop_assert_eq!(reopened.load(owner_a).unwrap(), expected_a);
        prop_assert_eq!(reopened.load(owner_b).unwrap(), expected_b);

        let mut expected_owners = vec![identity_key(owner_a), identity_key(owner_b)];
        expected_owners.sort();
        prop_assert_eq!(reopened.owners().unwrap(), expected_owners);
    }

    #[test]
    fn foreign_root_is_rejected_by_save_and_update_without_mutating_state(
        owner in prop::array::uniform32(any::<u8>()),
        other in prop::array::uniform32(any::<u8>()),
        reader in prop::array::uniform32(any::<u8>()),
        obj in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(owner != other);
        let store = GrantStore::in_memory().unwrap();
        let obj_hex = hex::encode(obj);

        let own_grant = make_root_grant("own", owner, reader, &obj_hex);
        store.update(owner, |set| set.insert_root(own_grant)).unwrap();
        let before = store.load(owner).unwrap();

        let foreign_grant = make_root_grant("foreign", other, reader, &obj_hex);
        let mut bad_set = before.clone();
        bad_set.insert_root(foreign_grant.clone()).unwrap();

        let save_err = store.save(owner, &bad_set).unwrap_err();
        prop_assert!(matches!(save_err, GrantStoreError::ForeignRoot { .. }), "expected ForeignRoot on save");
        prop_assert_eq!(store.load(owner).unwrap(), before.clone());

        let upd_err = store
            .update(owner, |set| set.insert_root(foreign_grant))
            .unwrap_err();
        prop_assert!(matches!(upd_err, GrantStoreError::ForeignRoot { .. }), "expected ForeignRoot on update");
        prop_assert_eq!(store.load(owner).unwrap(), before);
    }

    #[test]
    fn duplicate_grant_id_update_aborts_atomically_leaving_prior_state_intact(
        owner in prop::array::uniform32(any::<u8>()),
        reader in prop::array::uniform32(any::<u8>()),
        obj_1 in prop::array::uniform32(any::<u8>()),
        obj_2 in prop::array::uniform32(any::<u8>()),
    ) {
        let store = GrantStore::in_memory().unwrap();
        let g1 = make_root_grant("dup-id", owner, reader, &hex::encode(obj_1));
        store.update(owner, |set| set.insert_root(g1)).unwrap();
        let before = store.load(owner).unwrap();

        let g2_valid = make_root_grant("extra-id", owner, reader, &hex::encode(obj_2));
        let g2_dup = make_root_grant("dup-id", owner, reader, &hex::encode(obj_2));

        let err = store
            .update(owner, |set| {
                set.insert_root(g2_valid)?;
                set.insert_root(g2_dup)?;
                Ok(())
            })
            .unwrap_err();
        prop_assert!(matches!(err, GrantStoreError::Refused(_)));
        // Neither `extra-id` nor `dup-id` was committed.
        prop_assert_eq!(store.load(owner).unwrap(), before);
    }
}
