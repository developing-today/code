//! Property-based audit tests for `id_store::grant_store` (#14790, #22244).
//!
//! Covers non-redundant `GrantStore` invariants:
//! - `GrantStore::in_memory()` round-trips, sorted `owners()`, empty-owner reads, and
//!   overwrite-with-empty-set behavior.
//! - On-disk corrupt JSON row (`GrantStoreError::Decode`) rejection with cross-owner isolation.
//! - On-disk tampered foreign-root snapshot (`GrantStoreError::ForeignRoot`) rejection on
//!   `load()` and `update()` with cross-owner isolation.
//! - On-disk invalid snapshot version/payload rejection (`GrantStoreError::Load` / `Decode`)
//!   without panics or partial reads.
//! - Atomic rollback and `Display` formatting when `update()` introduces a foreign root.

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};
use id_store::grant_authority::identity_key;
use id_store::grant_store::{GRANT_STORE_FILE_NAME, GrantStore, GrantStoreError};
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use tempfile::tempdir;

const GRANT_SETS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("grant_sets_v1");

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

fn arb_key() -> impl Strategy<Value = AuthorKey> {
    prop::array::uniform32(any::<u8>())
}

fn arb_grant_name() -> impl Strategy<Value = String> {
    "g-[a-z0-9]{2,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn in_memory_store_empty_load_save_update_and_owners_order(
        owner_a in arb_key(),
        owner_b in arb_key(),
        reader in arb_key(),
        obj_a in arb_key(),
        obj_b in arb_key(),
        name_a in arb_grant_name(),
        name_b in arb_grant_name(),
    ) {
        prop_assume!(owner_a != owner_b);
        let Ok(store) = GrantStore::in_memory() else {
            return Err(TestCaseError::fail("GrantStore::in_memory failed"));
        };
        let Ok(initial_owners) = store.owners() else {
            return Err(TestCaseError::fail("initial owners failed"));
        };
        prop_assert!(initial_owners.is_empty());

        let Ok(empty_a) = store.load(owner_a) else {
            return Err(TestCaseError::fail("empty load failed"));
        };
        prop_assert_eq!(empty_a, GrantSet::new());

        let grant_a = make_root_grant(&name_a, owner_a, reader, &hex::encode(obj_a));
        let grant_b = make_root_grant(&name_b, owner_b, reader, &hex::encode(obj_b));

        if store.update(owner_a, |set| set.insert_root(grant_a.clone())).is_err() {
            return Err(TestCaseError::fail("update owner_a failed"));
        }
        let mut set_b = GrantSet::new();
        if set_b.insert_root(grant_b).is_err() {
            return Err(TestCaseError::fail("insert_root grant_b failed"));
        }
        if store.save(owner_b, &set_b).is_err() {
            return Err(TestCaseError::fail("save owner_b failed"));
        }

        let Ok(owners) = store.owners() else {
            return Err(TestCaseError::fail("owners failed"));
        };
        let mut expected_owners = vec![identity_key(owner_a), identity_key(owner_b)];
        expected_owners.sort();
        prop_assert_eq!(owners, expected_owners);

        // Overwriting owner_a with an empty set clears its grants on load while keeping row key.
        if store.save(owner_a, &GrantSet::new()).is_err() {
            return Err(TestCaseError::fail("save empty set failed"));
        }
        let Ok(cleared_a) = store.load(owner_a) else {
            return Err(TestCaseError::fail("load cleared owner_a failed"));
        };
        prop_assert_eq!(cleared_a, GrantSet::new());

        let Ok(loaded_b) = store.load(owner_b) else {
            return Err(TestCaseError::fail("load owner_b failed"));
        };
        prop_assert_eq!(loaded_b, set_b);
    }

    #[test]
    fn corrupt_json_row_returns_decode_error_without_affecting_other_owners(
        owner_a in arb_key(),
        owner_b in arb_key(),
        reader in arb_key(),
        obj_b in arb_key(),
        name_b in arb_grant_name(),
        garbage in prop::collection::vec(any::<u8>(), 1..=48),
    ) {
        prop_assume!(owner_a != owner_b);
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let path = dir.path().join(GRANT_STORE_FILE_NAME);

        let mut expected_b = GrantSet::new();
        if expected_b
            .insert_root(make_root_grant(&name_b, owner_b, reader, &hex::encode(obj_b)))
            .is_err()
        {
            return Err(TestCaseError::fail("insert_root failed"));
        }

        {
            let Ok(store) = GrantStore::open(&path) else {
                return Err(TestCaseError::fail("open failed"));
            };
            if store.save(owner_b, &expected_b).is_err() {
                return Err(TestCaseError::fail("save owner_b failed"));
            }
        }

        // Inject guaranteed-invalid JSON into owner_a's row directly in redb.
        let mut bad_json = b"{not-json:".to_vec();
        bad_json.extend_from_slice(&garbage);
        let owner_a_key = identity_key(owner_a);
        {
            let Ok(db) = Database::open(&path) else {
                return Err(TestCaseError::fail("Database::open failed"));
            };
            let Ok(tx) = db.begin_write() else {
                return Err(TestCaseError::fail("begin_write failed"));
            };
            {
                let Ok(mut table) = tx.open_table(GRANT_SETS) else {
                    return Err(TestCaseError::fail("open_table failed"));
                };
                if table.insert(owner_a_key.as_str(), bad_json.as_slice()).is_err() {
                    return Err(TestCaseError::fail("corrupt insert failed"));
                }
            }
            if tx.commit().is_err() {
                return Err(TestCaseError::fail("corrupt commit failed"));
            }
        }

        let Ok(reopened) = GrantStore::open(&path) else {
            return Err(TestCaseError::fail("reopen failed"));
        };
        match reopened.load(owner_a) {
            Err(err @ GrantStoreError::Decode { ref owner, .. }) => {
                prop_assert_eq!(owner.as_str(), owner_a_key.as_str());
                let msg = format!("{err}");
                prop_assert!(msg.contains("unreadable"));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Decode error for corrupt row, got {other:?}"
                )));
            }
        }
        prop_assert!(matches!(
            reopened.update(owner_a, |_| Ok(())),
            Err(GrantStoreError::Decode { .. })
        ));

        // Healthy owner_b remains completely unaffected.
        let Ok(got_b) = reopened.load(owner_b) else {
            return Err(TestCaseError::fail("healthy owner_b load failed"));
        };
        prop_assert_eq!(got_b, expected_b);
    }

    #[test]
    fn tampered_foreign_root_on_disk_returns_foreign_root_error_on_load_and_update(
        owner_a in arb_key(),
        owner_b in arb_key(),
        reader in arb_key(),
        obj_a in arb_key(),
        obj_b in arb_key(),
        foreign_name in arb_grant_name(),
        healthy_name in arb_grant_name(),
    ) {
        prop_assume!(owner_a != owner_b);
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let path = dir.path().join(GRANT_STORE_FILE_NAME);

        let mut foreign_set = GrantSet::new();
        if foreign_set
            .insert_root(make_root_grant(
                &foreign_name,
                owner_b,
                reader,
                &hex::encode(obj_a),
            ))
            .is_err()
        {
            return Err(TestCaseError::fail("insert foreign root failed"));
        }
        let Ok(foreign_bytes) = serde_json::to_vec(&foreign_set.to_snapshot()) else {
            return Err(TestCaseError::fail("serialize foreign snapshot failed"));
        };

        let mut healthy_b = GrantSet::new();
        if healthy_b
            .insert_root(make_root_grant(
                &healthy_name,
                owner_b,
                reader,
                &hex::encode(obj_b),
            ))
            .is_err()
        {
            return Err(TestCaseError::fail("insert healthy root failed"));
        }

        {
            let Ok(store) = GrantStore::open(&path) else {
                return Err(TestCaseError::fail("open failed"));
            };
            if store.save(owner_b, &healthy_b).is_err() {
                return Err(TestCaseError::fail("save owner_b failed"));
            }
        }

        let owner_a_key = identity_key(owner_a);
        {
            let Ok(db) = Database::open(&path) else {
                return Err(TestCaseError::fail("Database::open failed"));
            };
            let Ok(tx) = db.begin_write() else {
                return Err(TestCaseError::fail("begin_write failed"));
            };
            {
                let Ok(mut table) = tx.open_table(GRANT_SETS) else {
                    return Err(TestCaseError::fail("open_table failed"));
                };
                if table
                    .insert(owner_a_key.as_str(), foreign_bytes.as_slice())
                    .is_err()
                {
                    return Err(TestCaseError::fail("tampered insert failed"));
                }
            }
            if tx.commit().is_err() {
                return Err(TestCaseError::fail("tampered commit failed"));
            }
        }

        let Ok(reopened) = GrantStore::open(&path) else {
            return Err(TestCaseError::fail("reopen failed"));
        };
        match reopened.load(owner_a) {
            Err(err @ GrantStoreError::ForeignRoot { ref owner, ref grant }) => {
                prop_assert_eq!(owner.as_str(), owner_a_key.as_str());
                prop_assert_eq!(grant.0.as_str(), foreign_name.as_str());
                let msg = format!("{err}");
                prop_assert!(msg.contains("issued by someone else"));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected ForeignRoot error on tampered row, got {other:?}"
                )));
            }
        }
        prop_assert!(matches!(
            reopened.update(owner_a, |_| Ok(())),
            Err(GrantStoreError::ForeignRoot { .. })
        ));

        let Ok(got_b) = reopened.load(owner_b) else {
            return Err(TestCaseError::fail("healthy owner_b load failed"));
        };
        prop_assert_eq!(got_b, healthy_b);
    }

    #[test]
    fn invalid_snapshot_version_on_disk_is_rejected_with_owner_isolation(
        owner_a in arb_key(),
        owner_b in arb_key(),
        reader in arb_key(),
        obj_b in arb_key(),
        name_b in arb_grant_name(),
        bad_version in 99_u32..=999_999_u32,
    ) {
        prop_assume!(owner_a != owner_b);
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let path = dir.path().join(GRANT_STORE_FILE_NAME);

        let mut healthy_b = GrantSet::new();
        if healthy_b
            .insert_root(make_root_grant(&name_b, owner_b, reader, &hex::encode(obj_b)))
            .is_err()
        {
            return Err(TestCaseError::fail("insert_root failed"));
        }

        {
            let Ok(store) = GrantStore::open(&path) else {
                return Err(TestCaseError::fail("open failed"));
            };
            if store.save(owner_b, &healthy_b).is_err() {
                return Err(TestCaseError::fail("save owner_b failed"));
            }
        }

        let bad_snapshot = format!(
            "{{"version":{bad_version},"grants":[],"revocations":[]}}"
        );
        let owner_a_key = identity_key(owner_a);
        {
            let Ok(db) = Database::open(&path) else {
                return Err(TestCaseError::fail("Database::open failed"));
            };
            let Ok(tx) = db.begin_write() else {
                return Err(TestCaseError::fail("begin_write failed"));
            };
            {
                let Ok(mut table) = tx.open_table(GRANT_SETS) else {
                    return Err(TestCaseError::fail("open_table failed"));
                };
                if table
                    .insert(owner_a_key.as_str(), bad_snapshot.as_bytes())
                    .is_err()
                {
                    return Err(TestCaseError::fail("bad snapshot insert failed"));
                }
            }
            if tx.commit().is_err() {
                return Err(TestCaseError::fail("bad snapshot commit failed"));
            }
        }

        let Ok(reopened) = GrantStore::open(&path) else {
            return Err(TestCaseError::fail("reopen failed"));
        };
        prop_assert!(matches!(
            reopened.load(owner_a),
            Err(GrantStoreError::Load { .. } | GrantStoreError::Decode { .. })
        ));
        prop_assert!(matches!(
            reopened.update(owner_a, |_| Ok(())),
            Err(GrantStoreError::Load { .. } | GrantStoreError::Decode { .. })
        ));

        let Ok(got_b) = reopened.load(owner_b) else {
            return Err(TestCaseError::fail("healthy owner_b load failed"));
        };
        prop_assert_eq!(got_b, healthy_b);
    }

    #[test]
    fn update_introducing_foreign_root_rolls_back_and_formats_display(
        owner_a in arb_key(),
        owner_b in arb_key(),
        reader in arb_key(),
        obj_a in arb_key(),
        obj_b in arb_key(),
        name_a in arb_grant_name(),
        name_b in arb_grant_name(),
    ) {
        prop_assume!(owner_a != owner_b && name_a != name_b);
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let path = dir.path().join(GRANT_STORE_FILE_NAME);

        let store = match GrantStore::open(&path) {
            Ok(s) => s,
            Err(_) => return Err(TestCaseError::fail("open failed")),
        };

        let initial_grant = make_root_grant(&name_a, owner_a, reader, &hex::encode(obj_a));
        if store.update(owner_a, |set| set.insert_root(initial_grant)).is_err() {
            return Err(TestCaseError::fail("initial update failed"));
        }
        let Ok(before) = store.load(owner_a) else {
            return Err(TestCaseError::fail("load before failed"));
        };

        let foreign_grant = make_root_grant(&name_b, owner_b, reader, &hex::encode(obj_b));
        match store.update(owner_a, |set| set.insert_root(foreign_grant)) {
            Err(err @ GrantStoreError::ForeignRoot { ref grant, .. }) => {
                prop_assert_eq!(grant.0.as_str(), name_b.as_str());
                let msg = format!("{err}");
                prop_assert!(!msg.is_empty());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected ForeignRoot from update, got {other:?}"
                )));
            }
        }
        drop(store);

        let Ok(reopened) = GrantStore::open(&path) else {
            return Err(TestCaseError::fail("reopen failed"));
        };
        let Ok(after) = reopened.load(owner_a) else {
            return Err(TestCaseError::fail("load after failed"));
        };
        prop_assert_eq!(after, before);
    }
}
