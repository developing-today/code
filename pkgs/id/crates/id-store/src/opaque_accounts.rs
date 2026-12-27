//! Persistent storage for OPAQUE password-login accounts (#13710).
//!
//! One record per OPAQUE account: the RFC 9807 registration record
//! (`password_file`) and the client's ID key *ciphertext*, exactly the
//! [`OpaqueAccountRecord`] the core hands back. Neither field lets the
//! server learn the password or the ID key; the record is what a login
//! answers against and what a successful login returns to the client.
//!
//! Who may write a record is the authorizer's decision
//! ([`crate::login_authorizer`]); this store only keeps it.

use std::fmt;
use std::sync::Arc;

use anyhow::{Result, bail};
use id_core::login_binding::AuthAccount;
use id_core::opaque_login::OpaqueAccountRecord;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

const ACCOUNTS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("login_opaque_accounts_v1");

/// The OPAQUE account records attached to the ID store database.
pub struct OpaqueAccountStore {
    database: Arc<Database>,
}

impl fmt::Debug for OpaqueAccountStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OpaqueAccountStore { .. }")
    }
}

impl OpaqueAccountStore {
    /// Attach the OPAQUE account table to an open ID database.
    ///
    /// # Errors
    ///
    /// The database's errors.
    pub fn new(database: Arc<Database>) -> Result<Self> {
        let transaction = database.begin_write()?;
        transaction.open_table(ACCOUNTS)?;
        transaction.commit()?;
        Ok(Self { database })
    }

    /// The stored record for an OPAQUE account, if one is registered.
    ///
    /// # Errors
    ///
    /// The database's errors, a non-OPAQUE account, or a corrupt record.
    pub fn record(&self, account: &AuthAccount) -> Result<Option<OpaqueAccountRecord>> {
        let id = account_id(account)?;
        let transaction = self.database.begin_read()?;
        let table = transaction.open_table(ACCOUNTS)?;
        let bytes = table.get(id)?.map(|entry| entry.value().to_vec());
        bytes.map(|bytes| decode(&bytes)).transpose()
    }

    /// Store (or replace) the record for an OPAQUE account.
    ///
    /// # Errors
    ///
    /// The database's errors, or a non-OPAQUE account.
    pub fn put(&self, account: &AuthAccount, record: &OpaqueAccountRecord) -> Result<()> {
        let id = account_id(account)?;
        let bytes = encode(record)?;
        let transaction = self.database.begin_write()?;
        {
            let mut table = transaction.open_table(ACCOUNTS)?;
            table.insert(id, bytes.as_slice())?;
        }
        transaction.commit()?;
        Ok(())
    }
}

fn account_id(account: &AuthAccount) -> Result<&str> {
    match account {
        AuthAccount::Opaque { account_id } => Ok(account_id.as_str()),
        AuthAccount::Oidc { .. } => bail!("not an OPAQUE account"),
    }
}

/// `u32` big-endian length of the password file, the password file,
/// then the wrapped ID key.
fn encode(record: &OpaqueAccountRecord) -> Result<Vec<u8>> {
    let len = u32::try_from(record.password_file.len())?;
    let mut out = Vec::with_capacity(4 + record.password_file.len() + record.wrapped_id_key.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&record.password_file);
    out.extend_from_slice(&record.wrapped_id_key);
    Ok(out)
}

fn decode(bytes: &[u8]) -> Result<OpaqueAccountRecord> {
    let Some((len, rest)) = bytes.split_first_chunk::<4>() else {
        bail!("corrupt OPAQUE account record");
    };
    let len = usize::try_from(u32::from_be_bytes(*len))?;
    if rest.len() < len {
        bail!("corrupt OPAQUE account record");
    }
    let (password_file, wrapped_id_key) = rest.split_at(len);
    Ok(OpaqueAccountRecord {
        password_file: password_file.to_vec(),
        wrapped_id_key: wrapped_id_key.to_vec(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::sync::Arc;

    use id_core::login_binding::AuthAccount;
    use id_core::opaque_login::OpaqueAccountRecord;
    use redb::Database;
    use tempfile::tempdir;

    use super::{OpaqueAccountStore, decode, encode};

    #[test]
    fn records_round_trip_and_survive_reopening() -> anyhow::Result<()> {
        let directory = tempdir()?;
        let path = directory.path().join("id.redb");
        let alice = AuthAccount::opaque("alice").expect("valid account");
        let record = OpaqueAccountRecord {
            password_file: vec![1, 2, 3],
            wrapped_id_key: vec![9; 40],
        };
        let store = OpaqueAccountStore::new(Arc::new(Database::create(&path)?))?;
        assert_eq!(store.record(&alice)?, None);
        store.put(&alice, &record)?;
        drop(store);

        let reopened = OpaqueAccountStore::new(Arc::new(Database::open(&path)?))?;
        assert_eq!(reopened.record(&alice)?, Some(record));
        let bob = AuthAccount::opaque("bob").expect("valid account");
        assert_eq!(reopened.record(&bob)?, None);
        Ok(())
    }

    #[test]
    fn oidc_accounts_and_corrupt_records_are_refused() {
        let oidc =
            AuthAccount::oidc("https://accounts.google.com", "12345").expect("valid account");
        let directory = tempdir().unwrap();
        let store = OpaqueAccountStore::new(Arc::new(
            Database::create(directory.path().join("id.redb")).unwrap(),
        ))
        .unwrap();
        assert!(store.record(&oidc).is_err());
        assert!(decode(&[0, 0]).is_err());
        assert!(decode(&[0, 0, 0, 9, 1]).is_err());
        let empty = OpaqueAccountRecord {
            password_file: Vec::new(),
            wrapped_id_key: Vec::new(),
        };
        assert_eq!(decode(&encode(&empty).unwrap()).unwrap(), empty);
    }
}
