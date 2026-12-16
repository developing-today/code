//! Durable selective-sharing grants (#14790; IDEA-0177, #22244).
//!
//! [`crate::grant_authority`] answers reads from an owner's live
//! [`GrantSet`]; this module keeps that set across restarts. Each
//! owner's set is stored as its versioned [`GrantSetSnapshot`] in one
//! row of an embedded `redb` database (`.grants.redb`), keyed by the
//! owner's identity key ([`identity_key`]).
//!
//! Three rules hold for every stored set:
//!
//! - **Loads re-check.** A row is read back through
//!   [`GrantSet::from_snapshot`], which re-validates every grant and
//!   every delegation's attenuation. A row that fails any check loads
//!   nothing and is reported, never served partly.
//! - **An owner's row holds only that owner's roots.** Every root grant
//!   in it must be issued by the owner. A foreign root would admit
//!   nobody under [`GrantSet::authorize_rooted_in`] anyway, so the store
//!   refuses to write one and refuses to load a row that holds one.
//! - **A change commits whole or not at all.** [`GrantStore::update`]
//!   reads the set, applies the change and writes the result in one
//!   write transaction; a change the grants model refuses leaves the
//!   stored row as it was.
//!
//! An owner with no row has the empty set.

use std::fmt;
use std::path::Path;

use id_core::waiting::AuthorKey;
use id_grants::{GrantError, GrantId, GrantSet, GrantSetSnapshot, LoadError};
use redb::{
    Database, ReadableDatabase as _, ReadableTable as _, TableDefinition, TableError,
    WriteTransaction,
};

use crate::grant_authority::identity_key;

/// Default filename for the grant store.
pub const GRANT_STORE_FILE_NAME: &str = ".grants.redb";

/// Owner identity key → JSON [`GrantSetSnapshot`].
const GRANT_SETS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("grant_sets_v1");

/// Why a grant store call failed.
#[derive(Debug)]
pub enum GrantStoreError {
    /// The database failed.
    Storage(Box<redb::Error>),
    /// An owner's row is not a snapshot this store can read.
    Decode {
        /// The owner whose row failed.
        owner: String,
        /// What the decoder said.
        detail: String,
    },
    /// An owner's row decoded but failed the grants model's checks.
    Load {
        /// The owner whose row failed.
        owner: String,
        /// The first check that failed.
        error: LoadError,
    },
    /// An owner's set holds a root grant someone else issued.
    ForeignRoot {
        /// The owner whose set it is.
        owner: String,
        /// The foreign root grant.
        grant: GrantId,
    },
    /// The grants model refused the change; nothing was written.
    Refused(GrantError),
}

impl fmt::Display for GrantStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(err) => write!(f, "grant store: {err}"),
            Self::Decode { owner, detail } => {
                write!(f, "grant store: row for {owner} is unreadable: {detail}")
            }
            Self::Load { owner, error } => {
                write!(f, "grant store: row for {owner} failed its checks: {error}")
            }
            Self::ForeignRoot { owner, grant } => write!(
                f,
                "grant store: set for {owner} holds root grant {grant} issued by someone else"
            ),
            Self::Refused(err) => write!(f, "grant store: change refused: {err}"),
        }
    }
}

impl std::error::Error for GrantStoreError {}

fn storage(err: impl Into<redb::Error>) -> GrantStoreError {
    GrantStoreError::Storage(Box::new(err.into()))
}

/// Every owner's grant set, kept durably.
#[derive(Debug)]
pub struct GrantStore {
    db: Database,
}

impl GrantStore {
    /// Opens the store at `path`, creating it if it does not exist.
    ///
    /// # Errors
    ///
    /// [`GrantStoreError::Storage`] when the database cannot be opened
    /// or its table cannot be created.
    pub fn open(path: &Path) -> Result<Self, GrantStoreError> {
        Self::init(Database::create(path).map_err(storage)?)
    }

    /// An ephemeral store that writes no files.
    ///
    /// # Errors
    ///
    /// [`GrantStoreError::Storage`] when the in-memory database fails.
    pub fn in_memory() -> Result<Self, GrantStoreError> {
        let db = Database::builder()
            .create_with_backend(redb::backends::InMemoryBackend::new())
            .map_err(storage)?;
        Self::init(db)
    }

    fn init(db: Database) -> Result<Self, GrantStoreError> {
        let txn = db.begin_write().map_err(storage)?;
        txn.open_table(GRANT_SETS).map_err(storage)?;
        txn.commit().map_err(storage)?;
        Ok(Self { db })
    }

    /// The owner's stored set, re-checked; the empty set when the owner
    /// has none.
    ///
    /// # Errors
    ///
    /// [`GrantStoreError::Decode`], [`GrantStoreError::Load`] or
    /// [`GrantStoreError::ForeignRoot`] when the stored row fails, and
    /// [`GrantStoreError::Storage`] when the database does.
    pub fn load(&self, owner: AuthorKey) -> Result<GrantSet, GrantStoreError> {
        let owner = identity_key(owner);
        let txn = self.db.begin_read().map_err(storage)?;
        let table = match txn.open_table(GRANT_SETS) {
            Ok(table) => table,
            Err(TableError::TableDoesNotExist(_)) => return Ok(GrantSet::new()),
            Err(err) => return Err(storage(err)),
        };
        let row = table.get(owner.as_str()).map_err(storage)?;
        match row {
            Some(bytes) => decode(&owner, bytes.value()),
            None => Ok(GrantSet::new()),
        }
    }

    /// Replaces the owner's stored set with `set`.
    ///
    /// # Errors
    ///
    /// [`GrantStoreError::ForeignRoot`] when `set` holds a root grant
    /// another identity issued (nothing is written), and
    /// [`GrantStoreError::Storage`] when the database fails.
    pub fn save(&self, owner: AuthorKey, set: &GrantSet) -> Result<(), GrantStoreError> {
        let owner = identity_key(owner);
        let txn = self.db.begin_write().map_err(storage)?;
        write_set(&txn, &owner, set)?;
        txn.commit().map_err(storage)
    }

    /// Applies `change` to the owner's set and stores the result, in one
    /// write transaction. When `change` returns an error, or the result
    /// holds a foreign root, the stored row is left as it was.
    ///
    /// # Errors
    ///
    /// [`GrantStoreError::Refused`] with `change`'s error, any error
    /// [`GrantStore::load`] or [`GrantStore::save`] reports.
    pub fn update<T>(
        &self,
        owner: AuthorKey,
        change: impl FnOnce(&mut GrantSet) -> Result<T, GrantError>,
    ) -> Result<T, GrantStoreError> {
        let owner = identity_key(owner);
        let txn = self.db.begin_write().map_err(storage)?;
        let mut set = {
            let table = txn.open_table(GRANT_SETS).map_err(storage)?;
            let row = table.get(owner.as_str()).map_err(storage)?;
            match row {
                Some(bytes) => decode(&owner, bytes.value())?,
                None => GrantSet::new(),
            }
        };
        // Returning early drops `txn` uncommitted, which aborts it.
        let answer = change(&mut set).map_err(GrantStoreError::Refused)?;
        write_set(&txn, &owner, &set)?;
        txn.commit().map_err(storage)?;
        Ok(answer)
    }

    /// The identity keys of every owner with a stored row, in order.
    ///
    /// # Errors
    ///
    /// [`GrantStoreError::Storage`] when the database fails.
    pub fn owners(&self) -> Result<Vec<String>, GrantStoreError> {
        let txn = self.db.begin_read().map_err(storage)?;
        let table = match txn.open_table(GRANT_SETS) {
            Ok(table) => table,
            Err(TableError::TableDoesNotExist(_)) => return Ok(Vec::new()),
            Err(err) => return Err(storage(err)),
        };
        let mut owners = Vec::new();
        for entry in table.iter().map_err(storage)? {
            let (key, _) = entry.map_err(storage)?;
            owners.push(key.value().to_owned());
        }
        Ok(owners)
    }
}

/// Refuses a set holding a root grant `owner` did not issue.
fn check_roots(owner: &str, set: &GrantSet) -> Result<(), GrantStoreError> {
    match set
        .grants()
        .find(|grant| grant.parent.is_none() && grant.issuer != owner)
    {
        Some(foreign) => Err(GrantStoreError::ForeignRoot {
            owner: owner.to_owned(),
            grant: foreign.id.clone(),
        }),
        None => Ok(()),
    }
}

fn decode(owner: &str, bytes: &[u8]) -> Result<GrantSet, GrantStoreError> {
    let snapshot: GrantSetSnapshot =
        serde_json::from_slice(bytes).map_err(|err| GrantStoreError::Decode {
            owner: owner.to_owned(),
            detail: err.to_string(),
        })?;
    let set = GrantSet::from_snapshot(snapshot).map_err(|error| GrantStoreError::Load {
        owner: owner.to_owned(),
        error,
    })?;
    check_roots(owner, &set)?;
    Ok(set)
}

fn write_set(txn: &WriteTransaction, owner: &str, set: &GrantSet) -> Result<(), GrantStoreError> {
    check_roots(owner, set)?;
    let bytes = serde_json::to_vec(&set.to_snapshot()).map_err(|err| GrantStoreError::Decode {
        owner: owner.to_owned(),
        detail: err.to_string(),
    })?;
    let mut table = txn.open_table(GRANT_SETS).map_err(storage)?;
    table.insert(owner, bytes.as_slice()).map_err(storage)?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::BTreeSet;

    use id_grants::{
        AccessRequest, Decision, Delegation, Duration, Grant, Operation, Requester, Scope, Subject,
    };

    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn author(byte: u8) -> AuthorKey {
        [byte; 32]
    }

    fn read_grant(name: &str, issuer: AuthorKey, reader: AuthorKey) -> Grant {
        Grant {
            id: GrantId(name.to_owned()),
            issuer: identity_key(issuer),
            subject: Subject::Identity(identity_key(reader)),
            scopes: BTreeSet::from([Scope::Object("aa".repeat(32))]),
            operations: BTreeSet::from([Operation::Read]),
            duration: Duration::Standing,
            delegation: Delegation::default(),
            parent: None,
        }
    }

    #[test]
    fn test_an_owner_without_a_row_has_the_empty_set() {
        let store = GrantStore::in_memory().unwrap();
        assert_eq!(store.load(author(1)).unwrap(), GrantSet::new());
        assert_eq!(store.owners().unwrap(), Vec::<String>::new());
    }

    #[test]
    fn test_grants_revocations_and_served_snapshots_survive_a_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(GRANT_STORE_FILE_NAME);
        let expected = {
            let store = GrantStore::open(&path).unwrap();
            let mut delegable = read_grant("root", author(1), author(2));
            delegable.delegation = Delegation {
                may_delegate: true,
                may_redelegate: false,
            };
            store
                .update(author(1), |set| {
                    set.insert_root(delegable.clone())?;
                    let mut child = read_grant("child", author(2), author(3));
                    child.parent = Some(GrantId("root".to_owned()));
                    let delegator = Requester {
                        identity: identity_key(author(2)),
                        groups: BTreeSet::new(),
                    };
                    set.insert_delegated(child, &delegator, NOW)?;
                    let mut once = read_grant("once", author(1), author(4));
                    once.duration = Duration::SnapshotOnce;
                    set.insert_root(once)?;
                    set.insert_root(read_grant("gone", author(1), author(5)))?;
                    Ok(())
                })
                .unwrap();
            assert!(
                store
                    .update(author(1), |set| Ok(
                        set.consume_snapshot(&GrantId("once".to_owned()))
                    ))
                    .unwrap()
            );
            assert!(
                store
                    .update(author(1), |set| Ok(set.revoke(&GrantId("gone".to_owned()))))
                    .unwrap()
            );
            store.load(author(1)).unwrap()
        };
        let reopened = GrantStore::open(&path).unwrap();
        let loaded = reopened.load(author(1)).unwrap();
        assert_eq!(loaded, expected);
        assert_eq!(loaded.grants().count(), 4);
        assert!(loaded.is_live(&GrantId("child".to_owned()), NOW));
        assert!(!loaded.is_live(&GrantId("gone".to_owned()), NOW));
        // The served snapshot stays served: its grant admits nobody now.
        let object = "aa".repeat(32);
        let reader = Requester {
            identity: identity_key(author(4)),
            groups: BTreeSet::new(),
        };
        let request = AccessRequest {
            requester: Some(&reader),
            object: &object,
            collection: None,
            operation: Operation::Read,
            now: NOW,
        };
        assert_eq!(loaded.authorize(&request), Decision::Deny);
        assert_eq!(reopened.owners().unwrap(), vec![identity_key(author(1))]);
    }

    #[test]
    fn test_a_refused_change_writes_nothing() {
        let store = GrantStore::in_memory().unwrap();
        store
            .update(author(1), |set| {
                set.insert_root(read_grant("g1", author(1), author(2)))
            })
            .unwrap();
        let before = store.load(author(1)).unwrap();
        let err = store
            .update(author(1), |set| {
                set.insert_root(read_grant("g2", author(1), author(3)))?;
                // A duplicate id is refused after g2 went in; g2 must not stick.
                set.insert_root(read_grant("g1", author(1), author(4)))
            })
            .unwrap_err();
        assert!(matches!(
            err,
            GrantStoreError::Refused(GrantError::DuplicateId)
        ));
        assert_eq!(store.load(author(1)).unwrap(), before);
    }

    #[test]
    fn test_owners_are_kept_apart_and_foreign_roots_are_refused() {
        let store = GrantStore::in_memory().unwrap();
        store
            .update(author(1), |set| {
                set.insert_root(read_grant("g1", author(1), author(2)))
            })
            .unwrap();
        assert_eq!(store.load(author(2)).unwrap(), GrantSet::new());

        let mut foreign = GrantSet::new();
        foreign
            .insert_root(read_grant("x", author(9), author(2)))
            .unwrap();
        let err = store.save(author(1), &foreign).unwrap_err();
        assert!(matches!(err, GrantStoreError::ForeignRoot { ref grant, .. } if grant.0 == "x"));
        let err = store
            .update(author(1), |set| {
                set.insert_root(read_grant("y", author(9), author(2)))
            })
            .unwrap_err();
        assert!(matches!(err, GrantStoreError::ForeignRoot { .. }));
        assert_eq!(store.load(author(1)).unwrap().grants().count(), 1);
    }

    #[test]
    fn test_a_tampered_row_loads_nothing() {
        let store = GrantStore::in_memory().unwrap();
        let owner = identity_key(author(1));
        let write_raw = |bytes: &[u8]| {
            let txn = store.db.begin_write().unwrap();
            {
                let mut table = txn.open_table(GRANT_SETS).unwrap();
                table.insert(owner.as_str(), bytes).unwrap();
            }
            txn.commit().unwrap();
        };

        write_raw(b"not json");
        assert!(matches!(
            store.load(author(1)),
            Err(GrantStoreError::Decode { .. })
        ));

        // A delegated grant whose parent is missing fails the model's checks.
        let mut orphan = read_grant("child", author(2), author(3));
        orphan.parent = Some(GrantId("missing".to_owned()));
        let snapshot = GrantSetSnapshot {
            format: id_grants::SNAPSHOT_FORMAT,
            grants: vec![orphan],
            revoked: BTreeSet::new(),
            consumed: BTreeSet::new(),
        };
        write_raw(&serde_json::to_vec(&snapshot).unwrap());
        assert!(matches!(
            store.load(author(1)),
            Err(GrantStoreError::Load { .. })
        ));
        // A refused load also refuses an update over that row.
        assert!(store.update(author(1), |_| Ok(())).is_err());

        // A root another identity issued is refused on load.
        let snapshot = GrantSetSnapshot {
            format: id_grants::SNAPSHOT_FORMAT,
            grants: vec![read_grant("x", author(9), author(2))],
            revoked: BTreeSet::new(),
            consumed: BTreeSet::new(),
        };
        write_raw(&serde_json::to_vec(&snapshot).unwrap());
        assert!(matches!(
            store.load(author(1)),
            Err(GrantStoreError::ForeignRoot { .. })
        ));
    }
}
