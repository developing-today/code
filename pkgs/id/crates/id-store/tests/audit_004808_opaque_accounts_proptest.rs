//! Property-based tests for `id_store::opaque_accounts` redb persistence,
//! model equivalence, OIDC refusal, and fail-closed corruption guards
//! (Refs #13710, #10192, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;
use std::sync::Arc;

use id_core::login_binding::AuthAccount;
use id_core::opaque_login::OpaqueAccountRecord;
use id_store::opaque_accounts::OpaqueAccountStore;
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use tempfile::tempdir;

const RAW_ACCOUNTS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("login_opaque_accounts_v1");

fn arb_account_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,23}"
}

fn arb_record() -> impl Strategy<Value = OpaqueAccountRecord> {
    (
        prop::collection::vec(any::<u8>(), 0..256),
        prop::collection::vec(any::<u8>(), 0..256),
    )
        .prop_map(|(password_file, wrapped_id_key)| OpaqueAccountRecord {
            password_file,
            wrapped_id_key,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn put_get_overwrite_and_reopen_matches_reference_model(
        ops in prop::collection::vec((arb_account_id(), arb_record()), 1..16),
        probe_missing in arb_account_id(),
    ) {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("opaque_model.redb");
        let mut model: BTreeMap<String, OpaqueAccountRecord> = BTreeMap::new();

        {
            let db = Arc::new(Database::create(&path).expect("create redb"));
            let store = OpaqueAccountStore::new(db).expect("init store");

            for (account_id, record) in &ops {
                let account = AuthAccount::Opaque {
                    account_id: account_id.clone(),
                };
                store.put(&account, record).expect("put record");
                model.insert(account_id.clone(), record.clone());
                prop_assert_eq!(store.record(&account).expect("read back"), Some(record.clone()));
            }

            for (account_id, expected) in &model {
                let account = AuthAccount::Opaque {
                    account_id: account_id.clone(),
                };
                prop_assert_eq!(store.record(&account).expect("read model key"), Some(expected.clone()));
            }

            if !model.contains_key(&probe_missing) {
                let absent = AuthAccount::Opaque {
                    account_id: probe_missing.clone(),
                };
                prop_assert_eq!(store.record(&absent).expect("read missing"), None);
            }
        }

        // Reopen database from disk and verify exact state persistence.
        let reopened_db = Arc::new(Database::open(&path).expect("reopen redb"));
        let reopened = OpaqueAccountStore::new(reopened_db).expect("reinit store");
        for (account_id, expected) in &model {
            let account = AuthAccount::Opaque {
                account_id: account_id.clone(),
            };
            prop_assert_eq!(reopened.record(&account).expect("read after reopen"), Some(expected.clone()));
        }
    }

    #[test]
    fn overwrite_shrink_and_grow_leaves_no_trailing_bytes_and_isolates_peers(
        id_a in arb_account_id(),
        id_b in arb_account_id(),
        rec_large in (
            prop::collection::vec(any::<u8>(), 64..256),
            prop::collection::vec(any::<u8>(), 64..256),
        ),
        rec_small in (
            prop::collection::vec(any::<u8>(), 0..16),
            prop::collection::vec(any::<u8>(), 0..16),
        ),
        rec_b in arb_record(),
    ) {
        prop_assume!(id_a != id_b);
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("opaque_iso.redb");
        let db = Arc::new(Database::create(&path).expect("create redb"));
        let store = OpaqueAccountStore::new(db).expect("init store");

        let acct_a = AuthAccount::Opaque { account_id: id_a };
        let acct_b = AuthAccount::Opaque { account_id: id_b };
        let large = OpaqueAccountRecord {
            password_file: rec_large.0,
            wrapped_id_key: rec_large.1,
        };
        let small = OpaqueAccountRecord {
            password_file: rec_small.0,
            wrapped_id_key: rec_small.1,
        };

        store.put(&acct_a, &large).expect("put large");
        store.put(&acct_b, &rec_b).expect("put peer");
        store.put(&acct_a, &small).expect("overwrite smaller");

        prop_assert_eq!(store.record(&acct_a).expect("read small"), Some(small));
        prop_assert_eq!(store.record(&acct_b).expect("peer untouched"), Some(rec_b));
    }

    #[test]
    fn oidc_accounts_always_refused_for_read_and_write(
        issuer in "https://[a-z]{3,12}\\.example",
        subject_hash in any::<[u8; 32]>(),
        rec in arb_record(),
    ) {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("opaque_oidc.redb");
        let db = Arc::new(Database::create(&path).expect("create redb"));
        let store = OpaqueAccountStore::new(db).expect("init store");

        let oidc = AuthAccount::Oidc {
            issuer,
            subject_hash,
        };
        prop_assert!(store.record(&oidc).is_err());
        prop_assert!(store.put(&oidc, &rec).is_err());
    }

    #[test]
    fn corrupt_redb_value_bytes_fail_closed_on_read(
        account_id in arb_account_id(),
        short_bytes in prop::collection::vec(any::<u8>(), 0..4),
        trailing in prop::collection::vec(any::<u8>(), 0..32),
        extra_declared in 1u32..1024,
    ) {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("opaque_corrupt.redb");
        let db = Arc::new(Database::create(&path).expect("create redb"));
        let store = OpaqueAccountStore::new(Arc::clone(&db)).expect("init store");
        let account = AuthAccount::Opaque {
            account_id: account_id.clone(),
        };

        // Case 1: fewer than 4 header bytes.
        {
            let tx = db.begin_write().expect("begin write");
            {
                let mut table = tx.open_table(RAW_ACCOUNTS).expect("open raw table");
                table.insert(account_id.as_str(), short_bytes.as_slice()).expect("insert short");
            }
            tx.commit().expect("commit short");
        }
        prop_assert!(store.record(&account).is_err());

        // Case 2: declared password_file length exceeds remaining payload bytes.
        let declared_len = u32::try_from(trailing.len()).unwrap_or(0).saturating_add(extra_declared);
        let mut truncated = Vec::with_capacity(4 + trailing.len());
        truncated.extend_from_slice(&declared_len.to_be_bytes());
        truncated.extend_from_slice(&trailing);
        {
            let tx = db.begin_write().expect("begin write");
            {
                let mut table = tx.open_table(RAW_ACCOUNTS).expect("open raw table");
                table.insert(account_id.as_str(), truncated.as_slice()).expect("insert truncated");
            }
            tx.commit().expect("commit truncated");
        }
        prop_assert!(store.record(&account).is_err());
    }
}
