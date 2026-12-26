//! Defensive offline-replay verification guards for `id_store::grant_store`.
//!
//! Covers durable `redb` persistence across reopen, owner isolation, fail-closed
//! `GrantStoreError::ForeignRoot` rejection on `save` and `update`, and atomic
//! rollback when a grant-model mutation is refused mid-transaction.
//!
//! Refs #14790

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_grants::{
    Delegation, Duration, Grant, GrantError, GrantId, GrantSet, Operation, Scope, Subject,
};
use id_store::grant_authority::identity_key;
use id_store::grant_store::{GRANT_STORE_FILE_NAME, GrantStore, GrantStoreError};
use tempfile::tempdir;

fn author(byte: u8) -> AuthorKey {
    [byte; 32]
}

fn standing_read_grant(id: &str, issuer: AuthorKey, reader: AuthorKey) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: identity_key(issuer),
        subject: Subject::Identity(identity_key(reader)),
        scopes: BTreeSet::from([Scope::Object("bb".repeat(32))]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    }
}

#[test]
fn persisted_grant_set_and_revocation_survive_reopen_with_owner_isolation() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join(GRANT_STORE_FILE_NAME);
    let owner_a = author(1);
    let owner_b = author(2);
    let reader = author(3);

    {
        let store = GrantStore::open(&db_path).unwrap();
        store
            .update(owner_a, |set| {
                set.insert_root(standing_read_grant("grant-live", owner_a, reader))?;
                set.insert_root(standing_read_grant("grant-revoked", owner_a, reader))?;
                Ok(())
            })
            .unwrap();
        let revoked = store
            .update(owner_a, |set| {
                Ok(set.revoke(&GrantId("grant-revoked".to_owned())))
            })
            .unwrap();
        assert!(revoked);
    }

    let reopened = GrantStore::open(&db_path).unwrap();
    let loaded_a = reopened.load(owner_a).unwrap();
    assert_eq!(loaded_a.grants().count(), 2);
    assert_eq!(reopened.load(owner_b).unwrap(), GrantSet::new());
    assert_eq!(reopened.owners().unwrap(), vec![identity_key(owner_a)]);
}

#[test]
fn foreign_root_is_rejected_on_save_and_update_without_mutating_store() {
    let store = GrantStore::in_memory().unwrap();
    let owner = author(10);
    let foreign_issuer = author(99);
    let reader = author(11);

    store
        .update(owner, |set| {
            set.insert_root(standing_read_grant("own-root", owner, reader))
        })
        .unwrap();

    let mut foreign_set = GrantSet::new();
    foreign_set
        .insert_root(standing_read_grant("foreign-root", foreign_issuer, reader))
        .unwrap();

    let save_err = store.save(owner, &foreign_set).unwrap_err();
    assert!(matches!(
        save_err,
        GrantStoreError::ForeignRoot { ref grant, .. } if grant.0 == "foreign-root"
    ));

    let update_err = store
        .update(owner, |set| {
            set.insert_root(standing_read_grant(
                "foreign-root-2",
                foreign_issuer,
                reader,
            ))
        })
        .unwrap_err();
    assert!(matches!(update_err, GrantStoreError::ForeignRoot { .. }));

    // Original owner grant set must remain completely intact.
    assert_eq!(store.load(owner).unwrap().grants().count(), 1);
}

#[test]
fn refused_duplicate_grant_id_rolls_back_entire_update_transaction() {
    let store = GrantStore::in_memory().unwrap();
    let owner = author(20);
    let reader_a = author(21);
    let reader_b = author(22);

    store
        .update(owner, |set| {
            set.insert_root(standing_read_grant("g-1", owner, reader_a))
        })
        .unwrap();
    let snapshot_before = store.load(owner).unwrap();

    let err = store
        .update(owner, |set| {
            set.insert_root(standing_read_grant("g-2", owner, reader_b))?;
            set.insert_root(standing_read_grant("g-1", owner, reader_b))
        })
        .unwrap_err();
    assert!(matches!(
        err,
        GrantStoreError::Refused(GrantError::DuplicateId)
    ));
    assert_eq!(store.load(owner).unwrap(), snapshot_before);
}
