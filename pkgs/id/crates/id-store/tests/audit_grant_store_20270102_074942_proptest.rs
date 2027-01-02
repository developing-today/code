//! Property-based audit tests for `id_store::grant_store` (#14790, #22244).
//!
//! Strictly additive integration test suite validating owner isolation,
//! `save`/`load`/reopen round-trips, atomic rollback on refused `update`,
//! foreign-root rejection, and delegated grant persistence.

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_grants::{
    AccessRequest, Decision, Delegation, Duration, Grant, GrantError, GrantId, GrantSet, Operation,
    Requester, Scope, Subject,
};
use id_store::grant_authority::identity_key;
use id_store::grant_store::{GRANT_STORE_FILE_NAME, GrantStore, GrantStoreError};
use proptest::prelude::*;
use tempfile::tempdir;

const AUDIT_NOW: u64 = 1_800_000_000;

fn author(byte: u8) -> AuthorKey {
    [byte; 32]
}

fn object_id(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

fn read_grant(name: &str, issuer: AuthorKey, reader: AuthorKey, obj_byte: u8) -> Grant {
    Grant {
        id: GrantId(name.to_owned()),
        issuer: identity_key(issuer),
        subject: Subject::Identity(identity_key(reader)),
        scopes: BTreeSet::from([Scope::Object(object_id(obj_byte))]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    }
}

fn grant_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}".prop_map(|suffix| format!("g-{suffix}"))
}

proptest! {
    #[test]
    fn absent_owner_always_loads_empty_set_and_owners_list_stays_sorted_unique(
        raw_owners in prop::collection::btree_set(1u8..=200u8, 1..=6),
        probe_offset in 201u8..=254u8,
    ) {
        let Ok(store) = GrantStore::in_memory() else {
            return Err(TestCaseError::fail("in_memory GrantStore failed to open"));
        };

        let mut expected_keys = BTreeSet::new();
        for &byte in &raw_owners {
            let owner = author(byte);
            let mut set = GrantSet::new();
            let grant = read_grant("root-init", owner, author(255), byte);
            if set.insert_root(grant).is_err() {
                return Err(TestCaseError::fail("insert_root failed for fresh owner"));
            }
            if store.save(owner, &set).is_err() {
                return Err(TestCaseError::fail("save failed for valid owner set"));
            }
            expected_keys.insert(identity_key(owner));
        }

        let Ok(absent_set) = store.load(author(probe_offset)) else {
            return Err(TestCaseError::fail("load failed for absent owner"));
        };
        prop_assert_eq!(absent_set, GrantSet::new());

        let Ok(owners) = store.owners() else {
            return Err(TestCaseError::fail("owners() failed"));
        };
        let expected_vec: Vec<String> = expected_keys.into_iter().collect();
        prop_assert_eq!(owners, expected_vec);
    }

    #[test]
    fn save_load_and_disk_reopen_preserve_roots_revocations_and_consumed_snapshots(
        owner_byte in 1u8..=120u8,
        reader_byte in 121u8..=240u8,
        obj_byte in any::<u8>(),
        base_name in grant_name_strategy(),
        revoke_standing in any::<bool>(),
        consume_once in any::<bool>(),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let path = dir.path().join(GRANT_STORE_FILE_NAME);
        let owner = author(owner_byte);
        let reader = author(reader_byte);
        let standing_id = GrantId(format!("{base_name}-stand"));
        let once_id = GrantId(format!("{base_name}-once"));

        let expected = {
            let Ok(store) = GrantStore::open(&path) else {
                return Err(TestCaseError::fail("GrantStore::open failed"));
            };
            let standing = read_grant(&standing_id.0, owner, reader, obj_byte);
            let mut once = read_grant(&once_id.0, owner, reader, obj_byte);
            once.duration = Duration::SnapshotOnce;

            if store.update(owner, |set| {
                set.insert_root(standing)?;
                set.insert_root(once)?;
                Ok(())
            }).is_err() {
                return Err(TestCaseError::fail("update failed inserting valid roots"));
            }

            if revoke_standing {
                let Ok(revoked) = store.update(owner, |set| Ok(set.revoke(&standing_id))) else {
                    return Err(TestCaseError::fail("revoke update failed"));
                };
                prop_assert!(revoked);
            }
            if consume_once {
                let Ok(consumed) = store.update(owner, |set| Ok(set.consume_snapshot(&once_id))) else {
                    return Err(TestCaseError::fail("consume_snapshot update failed"));
                };
                prop_assert!(consumed);
            }

            let Ok(loaded) = store.load(owner) else {
                return Err(TestCaseError::fail("load before drop failed"));
            };
            loaded
        };

        let Ok(reopened) = GrantStore::open(&path) else {
            return Err(TestCaseError::fail("GrantStore reopen failed"));
        };
        let Ok(loaded) = reopened.load(owner) else {
            return Err(TestCaseError::fail("load after reopen failed"));
        };

        prop_assert_eq!(&loaded, &expected);
        prop_assert_eq!(loaded.grants().count(), 2);
        prop_assert_eq!(loaded.is_live(&standing_id, AUDIT_NOW), !revoke_standing);
        // `is_live` is lineage-only (present, unrevoked, unexpired):
        // whether a snapshot_once grant was consumed is answered by
        // `authorize` / `live_count`, not `is_live`, and the once grant
        // is never revoked here, so it stays live either way.
        prop_assert!(loaded.is_live(&once_id, AUDIT_NOW));
        prop_assert_eq!(loaded.revoked_count(), usize::from(revoke_standing));
        prop_assert_eq!(loaded.consumed_count(), usize::from(consume_once));
        prop_assert_eq!(
            loaded.live_count(AUDIT_NOW),
            usize::from(!revoke_standing) + usize::from(!consume_once)
        );

        // Both grants cover the same reader/object/read; authorize
        // names the lowest-id allowing grant (`-once` < `-stand`),
        // skipping a consumed snapshot_once and a revoked standing.
        let obj = object_id(obj_byte);
        let req_actor = Requester {
            identity: identity_key(reader),
            groups: BTreeSet::new(),
        };
        let req = AccessRequest {
            requester: Some(&req_actor),
            object: &obj,
            collection: None,
            operation: Operation::Read,
            now: AUDIT_NOW,
        };
        let expected_decision = if !consume_once {
            Decision::Allow(once_id.clone())
        } else if !revoke_standing {
            Decision::Allow(standing_id.clone())
        } else {
            Decision::Deny
        };
        prop_assert_eq!(loaded.authorize(&req), expected_decision);
    }

    #[test]
    fn update_rolls_back_atomically_when_change_returns_refused(
        owner_byte in 1u8..=120u8,
        reader_byte in 121u8..=240u8,
        obj_byte in any::<u8>(),
        first_name in grant_name_strategy(),
    ) {
        let Ok(store) = GrantStore::in_memory() else {
            return Err(TestCaseError::fail("in_memory GrantStore failed"));
        };
        let owner = author(owner_byte);
        let reader = author(reader_byte);
        let first_id = format!("{first_name}-a");
        let second_id = format!("{first_name}-b");

        if store
            .update(owner, |set| {
                set.insert_root(read_grant(&first_id, owner, reader, obj_byte))
            })
            .is_err()
        {
            return Err(TestCaseError::fail("initial root insert failed"));
        }

        let Ok(before) = store.load(owner) else {
            return Err(TestCaseError::fail("load before refused update failed"));
        };

        let result = store.update(owner, |set| {
            set.insert_root(read_grant(&second_id, owner, reader, obj_byte))?;
            set.insert_root(read_grant(&first_id, owner, reader, obj_byte))
        });

        let is_duplicate_refusal = matches!(
            result,
            Err(GrantStoreError::Refused(GrantError::DuplicateId))
        );
        prop_assert!(is_duplicate_refusal);

        let Ok(after) = store.load(owner) else {
            return Err(TestCaseError::fail("load after refused update failed"));
        };
        prop_assert_eq!(after, before);
    }

    #[test]
    fn foreign_root_is_refused_on_both_save_and_update_without_mutating_state(
        owner_byte in 1u8..=100u8,
        foreign_byte in 101u8..=200u8,
        reader_byte in 201u8..=250u8,
        obj_byte in any::<u8>(),
        grant_name in grant_name_strategy(),
    ) {
        let Ok(store) = GrantStore::in_memory() else {
            return Err(TestCaseError::fail("in_memory GrantStore failed"));
        };
        let owner = author(owner_byte);
        let foreign_issuer = author(foreign_byte);
        let reader = author(reader_byte);

        if store
            .update(owner, |set| {
                set.insert_root(read_grant("owned-root", owner, reader, obj_byte))
            })
            .is_err()
        {
            return Err(TestCaseError::fail("seed owner root failed"));
        }
        let Ok(before) = store.load(owner) else {
            return Err(TestCaseError::fail("load baseline failed"));
        };

        let mut foreign_set = GrantSet::new();
        if foreign_set
            .insert_root(read_grant(&grant_name, foreign_issuer, reader, obj_byte))
            .is_err()
        {
            return Err(TestCaseError::fail("insert_root into local foreign_set failed"));
        }

        let save_res = store.save(owner, &foreign_set);
        let save_err = match save_res {
            Err(err) => err,
            Ok(()) => return Err(TestCaseError::fail("save unexpectedly accepted foreign root")),
        };
        let expected_owner_key = identity_key(owner);
        let save_matches = matches!(
            &save_err,
            GrantStoreError::ForeignRoot { owner: err_owner, grant }
                if err_owner == &expected_owner_key && grant.0 == grant_name
        );
        prop_assert!(save_matches);
        let display_msg = format!("{save_err}");
        prop_assert!(display_msg.contains(&expected_owner_key));
        prop_assert!(display_msg.contains(&grant_name));

        let update_res = store.update(owner, |set| {
            set.insert_root(read_grant(&grant_name, foreign_issuer, reader, obj_byte))
        });
        let update_is_foreign_root =
            matches!(update_res, Err(GrantStoreError::ForeignRoot { .. }));
        prop_assert!(update_is_foreign_root);

        let Ok(after) = store.load(owner) else {
            return Err(TestCaseError::fail("load after foreign root rejection failed"));
        };
        prop_assert_eq!(after, before);
    }

    #[test]
    fn multi_owner_isolation_keeps_each_owners_grants_disjoint(
        owner_a_byte in 1u8..=100u8,
        owner_b_byte in 101u8..=200u8,
        reader_byte in 201u8..=250u8,
        obj_byte in any::<u8>(),
        grant_name in grant_name_strategy(),
    ) {
        let Ok(store) = GrantStore::in_memory() else {
            return Err(TestCaseError::fail("in_memory GrantStore failed"));
        };
        let owner_a = author(owner_a_byte);
        let owner_b = author(owner_b_byte);
        let reader = author(reader_byte);
        let id_a = GrantId(format!("{grant_name}-a"));
        let id_b = GrantId(format!("{grant_name}-b"));

        if store
            .update(owner_a, |set| {
                set.insert_root(read_grant(&id_a.0, owner_a, reader, obj_byte))
            })
            .is_err()
        {
            return Err(TestCaseError::fail("insert for owner_a failed"));
        }
        if store
            .update(owner_b, |set| {
                set.insert_root(read_grant(&id_b.0, owner_b, reader, obj_byte))
            })
            .is_err()
        {
            return Err(TestCaseError::fail("insert for owner_b failed"));
        }

        let Ok(b_before) = store.load(owner_b) else {
            return Err(TestCaseError::fail("load owner_b before mutation failed"));
        };

        if store
            .update(owner_a, |set| Ok(set.revoke(&id_a)))
            .is_err()
        {
            return Err(TestCaseError::fail("revoke for owner_a failed"));
        }

        let Ok(b_after) = store.load(owner_b) else {
            return Err(TestCaseError::fail("load owner_b after mutation failed"));
        };
        prop_assert_eq!(b_after, b_before);

        let Ok(owners) = store.owners() else {
            return Err(TestCaseError::fail("owners() failed"));
        };
        let mut expected = vec![identity_key(owner_a), identity_key(owner_b)];
        expected.sort();
        prop_assert_eq!(owners, expected);
    }

    #[test]
    fn delegated_grant_chain_survives_update_and_reopen_with_liveness_intact(
        owner_byte in 1u8..=80u8,
        delegate_byte in 81u8..=160u8,
        leaf_byte in 161u8..=240u8,
        obj_byte in any::<u8>(),
        base_name in grant_name_strategy(),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let path = dir.path().join(GRANT_STORE_FILE_NAME);
        let owner = author(owner_byte);
        let delegate = author(delegate_byte);
        let leaf = author(leaf_byte);
        let root_id = GrantId(format!("{base_name}-root"));
        let child_id = GrantId(format!("{base_name}-child"));

        {
            let Ok(store) = GrantStore::open(&path) else {
                return Err(TestCaseError::fail("GrantStore::open failed"));
            };
            let mut root = read_grant(&root_id.0, owner, delegate, obj_byte);
            root.delegation = Delegation {
                may_delegate: true,
                may_redelegate: false,
            };
            let mut child = read_grant(&child_id.0, delegate, leaf, obj_byte);
            child.parent = Some(root_id.clone());
            let delegator = Requester {
                identity: identity_key(delegate),
                groups: BTreeSet::new(),
            };

            if store
                .update(owner, |set| {
                    set.insert_root(root)?;
                    set.insert_delegated(child, &delegator, AUDIT_NOW)?;
                    Ok(())
                })
                .is_err()
            {
                return Err(TestCaseError::fail("delegated chain update failed"));
            }
        }

        let Ok(reopened) = GrantStore::open(&path) else {
            return Err(TestCaseError::fail("GrantStore reopen failed"));
        };
        let Ok(loaded) = reopened.load(owner) else {
            return Err(TestCaseError::fail("load after reopen failed"));
        };
        prop_assert_eq!(loaded.grants().count(), 2);
        prop_assert!(loaded.is_live(&root_id, AUDIT_NOW));
        prop_assert!(loaded.is_live(&child_id, AUDIT_NOW));
    }
}
