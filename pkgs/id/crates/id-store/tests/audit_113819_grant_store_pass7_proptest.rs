//! Pass 7 Batch 5 (`113819`) integration property tests for
//! `id_store::grant_store` (`Refs #4405`, `Refs #8750`).

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};
use id_store::grant_authority::identity_key;
use id_store::grant_store::{GRANT_STORE_FILE_NAME, GrantStore, GrantStoreError};
use proptest::prelude::*;

fn author(byte: u8) -> AuthorKey {
    [byte; 32]
}

fn make_root_grant(name: &str, issuer: AuthorKey, reader: AuthorKey, obj_byte: u8) -> Grant {
    Grant {
        id: GrantId(name.to_owned()),
        issuer: identity_key(issuer),
        subject: Subject::Identity(identity_key(reader)),
        scopes: BTreeSet::from([Scope::Object(hex::encode([obj_byte; 32]))]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn grant_store_empty_owner_loads_empty_and_save_load_roundtrips(
        owner_bytes in prop::collection::btree_set(1u8..30u8, 1..6),
        reader_b in 40u8..60u8,
        obj_b in any::<u8>(),
    ) {
        let store = GrantStore::in_memory()
            .map_err(|e| TestCaseError::fail(format!("in_memory failed: {e}")))?;

        let mut expected_owners = BTreeSet::new();
        for &ob in &owner_bytes {
            let owner = author(ob);
            let empty = store
                .load(owner)
                .map_err(|e| TestCaseError::fail(format!("initial load failed: {e}")))?;
            prop_assert_eq!(empty, GrantSet::new());

            let mut set = GrantSet::new();
            let g = make_root_grant(&format!("g-{ob}"), owner, author(reader_b), obj_b);
            set.insert_root(g)
                .map_err(|e| TestCaseError::fail(format!("insert_root failed: {e}")))?;
            store
                .save(owner, &set)
                .map_err(|e| TestCaseError::fail(format!("save failed: {e}")))?;

            let loaded = store
                .load(owner)
                .map_err(|e| TestCaseError::fail(format!("reload failed: {e}")))?;
            prop_assert_eq!(loaded, set);
            expected_owners.insert(identity_key(owner));
        }

        let owners = store
            .owners()
            .map_err(|e| TestCaseError::fail(format!("owners failed: {e}")))?;
        let expected_vec: Vec<String> = expected_owners.into_iter().collect();
        prop_assert_eq!(owners, expected_vec);
    }

    #[test]
    fn grant_store_rejects_foreign_root_on_save_and_update_atomically(
        owner_b in 1u8..20u8,
        foreign_offset in 1u8..20u8,
        reader_b in 60u8..80u8,
    ) {
        let owner = author(owner_b);
        let foreign = author(owner_b.wrapping_add(foreign_offset));
        prop_assume!(owner != foreign);

        let store = GrantStore::in_memory()
            .map_err(|e| TestCaseError::fail(format!("in_memory failed: {e}")))?;

        let mut initial = GrantSet::new();
        initial
            .insert_root(make_root_grant("own-root", owner, author(reader_b), 1))
            .map_err(|e| TestCaseError::fail(format!("insert_root failed: {e}")))?;
        store
            .save(owner, &initial)
            .map_err(|e| TestCaseError::fail(format!("save initial failed: {e}")))?;

        let mut bad_set = initial.clone();
        bad_set
            .insert_root(make_root_grant("foreign-root", foreign, author(reader_b), 2))
            .map_err(|e| TestCaseError::fail(format!("insert foreign failed: {e}")))?;

        let save_err = store.save(owner, &bad_set);
        let save_refused = matches!(save_err, Err(GrantStoreError::ForeignRoot { .. }));
        prop_assert!(save_refused);

        let update_err = store.update(owner, |set| {
            set.insert_root(make_root_grant("foreign-root-2", foreign, author(reader_b), 3))?;
            Ok(())
        });
        let update_refused = matches!(update_err, Err(GrantStoreError::ForeignRoot { .. }));
        prop_assert!(update_refused);

        let after = store
            .load(owner)
            .map_err(|e| TestCaseError::fail(format!("load after failed: {e}")))?;
        prop_assert_eq!(after, initial);
    }

    #[test]
    fn grant_store_update_refusal_aborts_without_partial_write(
        owner_b in 1u8..20u8,
        reader_b in 30u8..50u8,
    ) {
        let owner = author(owner_b);
        let store = GrantStore::in_memory()
            .map_err(|e| TestCaseError::fail(format!("in_memory failed: {e}")))?;

        store
            .update(owner, |set| {
                set.insert_root(make_root_grant("root-1", owner, author(reader_b), 1))?;
                Ok(())
            })
            .map_err(|e| TestCaseError::fail(format!("seed update failed: {e}")))?;
        let before = store
            .load(owner)
            .map_err(|e| TestCaseError::fail(format!("load before failed: {e}")))?;

        // Insert a brand-new grant then trigger DuplicateGrantId so the whole txn aborts.
        let refused = store.update(owner, |set| {
            set.insert_root(make_root_grant("root-2-should-rollback", owner, author(reader_b), 2))?;
            set.insert_root(make_root_grant("root-1", owner, author(reader_b), 1))?;
            Ok(())
        });
        prop_assert!(matches!(refused, Err(GrantStoreError::Refused(_))));

        let after = store
            .load(owner)
            .map_err(|e| TestCaseError::fail(format!("load after failed: {e}")))?;
        prop_assert_eq!(after, before);
    }

    #[test]
    fn grant_store_file_backed_reopen_preserves_grants_and_owners(
        owner_bytes in prop::collection::btree_set(1u8..20u8, 1..5),
        reader_b in 50u8..70u8,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let path = dir.path().join(GRANT_STORE_FILE_NAME);

        let mut expected_sets = Vec::new();
        {
            let store = GrantStore::open(&path)
                .map_err(|e| TestCaseError::fail(format!("open failed: {e}")))?;
            for &ob in &owner_bytes {
                let owner = author(ob);
                store
                    .update(owner, |set| {
                        set.insert_root(make_root_grant(
                            &format!("persist-{ob}"),
                            owner,
                            author(reader_b),
                            ob,
                        ))?;
                        Ok(())
                    })
                    .map_err(|e| TestCaseError::fail(format!("update failed: {e}")))?;
                let loaded = store
                    .load(owner)
                    .map_err(|e| TestCaseError::fail(format!("load failed: {e}")))?;
                expected_sets.push((owner, loaded));
            }
        }

        let reopened = GrantStore::open(&path)
            .map_err(|e| TestCaseError::fail(format!("reopen failed: {e}")))?;
        for (owner, expected) in expected_sets {
            let loaded = reopened
                .load(owner)
                .map_err(|e| TestCaseError::fail(format!("reopen load failed: {e}")))?;
            prop_assert_eq!(loaded, expected);
        }
        let owners = reopened
            .owners()
            .map_err(|e| TestCaseError::fail(format!("reopen owners failed: {e}")))?;
        prop_assert_eq!(owners.len(), owner_bytes.len());
    }
}
