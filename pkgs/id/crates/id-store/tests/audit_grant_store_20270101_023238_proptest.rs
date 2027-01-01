//! Property-based audit tests for `id_store::grant_store` (#14790, #22244, #4405, #5885).
//!
//! Producer batch: `id-store-audit-grant-store-20270101-023238-v1`
//! Model: `Gemini` (runtime exposes only the generic name `Gemini`)
//! Timestamp (UTC): `2027-01-01T02:32:38Z`
//! Timestamp (America/Chicago): `2026-12-31T20:32:38-06:00`

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantError, GrantId, GrantSet,
    Operation, Requester, Scope, Subject,
};
use id_store::grant_authority::identity_key;
use id_store::grant_store::{GRANT_STORE_FILE_NAME, GrantStore, GrantStoreError};
use proptest::prelude::*;

const TEST_NOW: u64 = 1_800_000_000;

fn author_key_strategy() -> impl Strategy<Value = AuthorKey> {
    any::<[u8; 32]>()
}

fn object_hex_strategy() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(hex::encode)
}

fn grant_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn make_root_grant(
    id: &str,
    issuer: AuthorKey,
    reader: AuthorKey,
    object_hex: &str,
    snapshot_once: bool,
    may_delegate: bool,
) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: identity_key(issuer),
        subject: Subject::Identity(identity_key(reader)),
        scopes: BTreeSet::from([Scope::Object(object_hex.to_owned())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: if snapshot_once {
            Duration::SnapshotOnce
        } else {
            Duration::Standing
        },
        delegation: Delegation {
            may_delegate,
            may_redelegate: false,
        },
        parent: None,
    }
}

fn store_err_to_test_err(context: &str, err: GrantStoreError) -> TestCaseError {
    TestCaseError::fail(format!("{context}: {err}"))
}

fn grant_err_to_test_err(context: &str, err: GrantError) -> TestCaseError {
    TestCaseError::fail(format!("{context}: {err}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_unwritten_owner_loads_empty_and_owners_empty(owner in author_key_strategy()) {
        let store = GrantStore::in_memory()
            .map_err(|err| store_err_to_test_err("in_memory failed", err))?;
        let loaded = store
            .load(owner)
            .map_err(|err| store_err_to_test_err("load failed", err))?;
        prop_assert_eq!(loaded, GrantSet::new());

        let owners = store
            .owners()
            .map_err(|err| store_err_to_test_err("owners failed", err))?;
        prop_assert!(owners.is_empty());
    }

    #[test]
    fn prop_save_load_roundtrip_and_owner_isolation(
        owner_a in author_key_strategy(),
        owner_b in author_key_strategy(),
        reader in author_key_strategy(),
        grant_ids in prop::collection::btree_set(grant_id_strategy(), 1..6),
        object_hex in object_hex_strategy(),
        snapshot_once in any::<bool>(),
        may_delegate in any::<bool>(),
    ) {
        prop_assume!(owner_a != owner_b);
        // A snapshot-once grant may not delegate (Grant::validate).
        prop_assume!(!snapshot_once || !may_delegate);

        let store = GrantStore::in_memory()
            .map_err(|err| store_err_to_test_err("in_memory failed", err))?;

        let mut expected = GrantSet::new();
        for id in &grant_ids {
            let grant = make_root_grant(
                id,
                owner_a,
                reader,
                &object_hex,
                snapshot_once,
                may_delegate,
            );
            expected
                .insert_root(grant)
                .map_err(|err| grant_err_to_test_err("insert_root failed", err))?;
        }

        store
            .save(owner_a, &expected)
            .map_err(|err| store_err_to_test_err("save failed", err))?;

        let loaded_a = store
            .load(owner_a)
            .map_err(|err| store_err_to_test_err("load owner_a failed", err))?;
        prop_assert_eq!(loaded_a, expected);

        let loaded_b = store
            .load(owner_b)
            .map_err(|err| store_err_to_test_err("load owner_b failed", err))?;
        prop_assert_eq!(loaded_b, GrantSet::new());

        let owners = store
            .owners()
            .map_err(|err| store_err_to_test_err("owners failed", err))?;
        prop_assert_eq!(owners, vec![identity_key(owner_a)]);
    }

    #[test]
    fn prop_multi_owner_sorted_keys_and_reopen_persistence(
        raw_owners in prop::collection::vec(author_key_strategy(), 1..5),
        reader in author_key_strategy(),
        object_hex in object_hex_strategy(),
    ) {
        let mut unique_owners = Vec::new();
        let mut seen = BTreeSet::new();
        for key in raw_owners {
            if seen.insert(key) {
                unique_owners.push(key);
            }
        }
        prop_assume!(!unique_owners.is_empty());

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join(GRANT_STORE_FILE_NAME);

        let mut expected_keys = BTreeSet::new();
        let mut expected_sets = Vec::new();
        {
            let store = GrantStore::open(&path)
                .map_err(|err| store_err_to_test_err("open failed", err))?;
            for (idx, owner) in unique_owners.iter().enumerate() {
                let id = format!("root-{idx}");
                let mut set = GrantSet::new();
                set.insert_root(make_root_grant(&id, *owner, reader, &object_hex, false, false))
                    .map_err(|err| grant_err_to_test_err("insert_root failed", err))?;
                store
                    .save(*owner, &set)
                    .map_err(|err| store_err_to_test_err("save failed", err))?;
                expected_keys.insert(identity_key(*owner));
                expected_sets.push((*owner, set));
            }
        }

        let reopened = GrantStore::open(&path)
            .map_err(|err| store_err_to_test_err("reopen failed", err))?;
        let owners = reopened
            .owners()
            .map_err(|err| store_err_to_test_err("owners failed", err))?;
        let expected_sorted: Vec<String> = expected_keys.into_iter().collect();
        prop_assert_eq!(owners, expected_sorted);

        for (owner, expected_set) in expected_sets {
            let loaded = reopened
                .load(owner)
                .map_err(|err| store_err_to_test_err("load after reopen failed", err))?;
            prop_assert_eq!(loaded, expected_set);
        }
    }

    #[test]
    fn prop_foreign_root_rejected_on_save_and_update_without_mutation(
        owner in author_key_strategy(),
        foreign_issuer in author_key_strategy(),
        reader in author_key_strategy(),
        valid_id in grant_id_strategy(),
        foreign_id in grant_id_strategy(),
        object_hex in object_hex_strategy(),
    ) {
        prop_assume!(owner != foreign_issuer);
        prop_assume!(valid_id != foreign_id);

        let store = GrantStore::in_memory()
            .map_err(|err| store_err_to_test_err("in_memory failed", err))?;

        store
            .update(owner, |set| {
                set.insert_root(make_root_grant(
                    &valid_id,
                    owner,
                    reader,
                    &object_hex,
                    false,
                    false,
                ))
            })
            .map_err(|err| store_err_to_test_err("initial update failed", err))?;
        let before = store
            .load(owner)
            .map_err(|err| store_err_to_test_err("load before failed", err))?;

        let mut foreign_set = GrantSet::new();
        foreign_set
            .insert_root(make_root_grant(
                &foreign_id,
                foreign_issuer,
                reader,
                &object_hex,
                false,
                false,
            ))
            .map_err(|err| grant_err_to_test_err("insert foreign root failed", err))?;

        match store.save(owner, &foreign_set) {
            Err(GrantStoreError::ForeignRoot {
                owner: err_owner,
                grant,
            }) => {
                prop_assert_eq!(err_owner, identity_key(owner));
                prop_assert_eq!(grant.0, foreign_id.clone());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected ForeignRoot on save, got {other:?}"
                )));
            }
        }

        match store.update(owner, |set| {
            set.insert_root(make_root_grant(
                &foreign_id,
                foreign_issuer,
                reader,
                &object_hex,
                false,
                false,
            ))
        }) {
            Err(GrantStoreError::ForeignRoot {
                owner: err_owner,
                grant,
            }) => {
                prop_assert_eq!(err_owner, identity_key(owner));
                prop_assert_eq!(grant.0, foreign_id);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected ForeignRoot on update, got {other:?}"
                )));
            }
        }

        let after = store
            .load(owner)
            .map_err(|err| store_err_to_test_err("load after failed", err))?;
        prop_assert_eq!(after, before);
    }

    #[test]
    fn prop_refused_update_rolls_back_all_prior_mutations(
        owner in author_key_strategy(),
        reader in author_key_strategy(),
        existing_id in grant_id_strategy(),
        staged_id in grant_id_strategy(),
        object_hex in object_hex_strategy(),
    ) {
        prop_assume!(existing_id != staged_id);

        let store = GrantStore::in_memory()
            .map_err(|err| store_err_to_test_err("in_memory failed", err))?;

        store
            .update(owner, |set| {
                set.insert_root(make_root_grant(
                    &existing_id,
                    owner,
                    reader,
                    &object_hex,
                    false,
                    false,
                ))
            })
            .map_err(|err| store_err_to_test_err("initial update failed", err))?;
        let before = store
            .load(owner)
            .map_err(|err| store_err_to_test_err("load before failed", err))?;

        let result = store.update(owner, |set| {
            set.insert_root(make_root_grant(
                &staged_id,
                owner,
                reader,
                &object_hex,
                false,
                false,
            ))?;
            set.insert_root(make_root_grant(
                &existing_id,
                owner,
                reader,
                &object_hex,
                false,
                false,
            ))
        });

        match result {
            Err(GrantStoreError::Refused(GrantError::DuplicateId)) => {}
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Refused(DuplicateId), got {other:?}"
                )));
            }
        }

        let after = store
            .load(owner)
            .map_err(|err| store_err_to_test_err("load after failed", err))?;
        prop_assert_eq!(after, before);
    }

    #[test]
    fn prop_delegation_revocation_and_snapshot_consumption_survive_reopen(
        owner in author_key_strategy(),
        delegate in author_key_strategy(),
        leaf in author_key_strategy(),
        object_hex in object_hex_strategy(),
        revoke_child in any::<bool>(),
        consume_once in any::<bool>(),
    ) {
        prop_assume!(owner != delegate);
        prop_assume!(delegate != leaf);
        prop_assume!(owner != leaf);

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join(GRANT_STORE_FILE_NAME);

        let expected = {
            let store = GrantStore::open(&path)
                .map_err(|err| store_err_to_test_err("open failed", err))?;
            store
                .update(owner, |set| {
                    set.insert_root(make_root_grant(
                        "root",
                        owner,
                        delegate,
                        &object_hex,
                        false,
                        true,
                    ))?;
                    let mut child =
                        make_root_grant("child", delegate, leaf, &object_hex, false, false);
                    child.parent = Some(GrantId("root".to_owned()));
                    let delegator = Requester {
                        identity: identity_key(delegate),
                        groups: BTreeSet::new(),
                    };
                    set.insert_delegated(child, &delegator, TEST_NOW)?;
                    set.insert_root(make_root_grant(
                        "once",
                        owner,
                        leaf,
                        &object_hex,
                        true,
                        false,
                    ))?;
                    Ok(())
                })
                .map_err(|err| store_err_to_test_err("seed update failed", err))?;

            if revoke_child {
                let revoked = store
                    .update(owner, |set| Ok(set.revoke(&GrantId("child".to_owned()))))
                    .map_err(|err| store_err_to_test_err("revoke update failed", err))?;
                prop_assert!(revoked);
            }
            if consume_once {
                let consumed = store
                    .update(owner, |set| {
                        Ok(set.consume_snapshot(&GrantId("once".to_owned())))
                    })
                    .map_err(|err| store_err_to_test_err("consume update failed", err))?;
                prop_assert!(consumed);
            }

            store
                .load(owner)
                .map_err(|err| store_err_to_test_err("load before reopen failed", err))?
        };

        let reopened = GrantStore::open(&path)
            .map_err(|err| store_err_to_test_err("reopen failed", err))?;
        let loaded = reopened
            .load(owner)
            .map_err(|err| store_err_to_test_err("load after reopen failed", err))?;
        prop_assert_eq!(&loaded, &expected);
        prop_assert_eq!(loaded.is_live(&GrantId("child".to_owned()), TEST_NOW), !revoke_child);

        let requester = Requester {
            identity: identity_key(leaf),
            groups: BTreeSet::new(),
        };
        let request = AccessRequest {
            requester: Some(&requester),
            object: &object_hex,
            collection: None,
            operation: Operation::Read,
            now: TEST_NOW,
        };
        // authorize names the lowest-id covering grant: "child" sorts
        // before "once", so a live child wins over the snapshot grant.
        let expected_decision = if !revoke_child {
            Decision::Allow(GrantId("child".to_owned()))
        } else if !consume_once {
            Decision::Allow(GrantId("once".to_owned()))
        } else {
            Decision::Deny
        };
        prop_assert_eq!(loaded.authorize(&request), expected_decision);
    }
}
