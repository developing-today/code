//! Property-based audit tests for `id_store::opaque_accounts` (#13710).
//!
//! Producer batch `id-store-audit-opaque-accounts-20270101-004228-v1`.
//! Verifies OPAQUE account persistence round-trips across reopen, overwrite
//! isolation, multi-account state-machine equivalence against a `BTreeMap`
//! oracle, OIDC account rejection, corrupt record error handling, and the
//! exact `u32_be(len) || password_file || wrapped_id_key` wire layout.

use std::collections::BTreeMap;
use std::sync::Arc;

use id_core::login_binding::AuthAccount;
use id_core::opaque_login::OpaqueAccountRecord;
use id_store::opaque_accounts::OpaqueAccountStore;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use tempfile::tempdir;

const RAW_ACCOUNTS_TABLE: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("login_opaque_accounts_v1");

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

fn make_opaque(name: &str) -> Result<AuthAccount, TestCaseError> {
    AuthAccount::opaque(name)
        .map_err(|err| TestCaseError::fail(format!("AuthAccount::opaque({name}) failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_opaque_put_and_record_roundtrip_and_reopen(
        account_name in "[a-z][a-z0-9]{0,15}",
        record in arb_record(),
    ) {
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("opaque.redb");
        let account = make_opaque(&account_name)?;

        let db = Database::create(&path)
            .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?;
        let store = OpaqueAccountStore::new(Arc::new(db))
            .map_err(|err| TestCaseError::fail(format!("OpaqueAccountStore::new failed: {err}")))?;

        // Debug representation must redact internal database state.
        prop_assert_eq!(format!("{store:?}"), String::from("OpaqueAccountStore { .. }"));

        let initial = store
            .record(&account)
            .map_err(|err| TestCaseError::fail(format!("initial record lookup failed: {err}")))?;
        prop_assert_eq!(initial, None);

        store
            .put(&account, &record)
            .map_err(|err| TestCaseError::fail(format!("put failed: {err}")))?;
        let fetched = store
            .record(&account)
            .map_err(|err| TestCaseError::fail(format!("record lookup failed: {err}")))?;
        prop_assert_eq!(fetched.as_ref(), Some(&record));
        drop(store);

        let reopened_db = Database::open(&path)
            .map_err(|err| TestCaseError::fail(format!("Database::open failed: {err}")))?;
        let reopened = OpaqueAccountStore::new(Arc::new(reopened_db))
            .map_err(|err| TestCaseError::fail(format!("reopen new failed: {err}")))?;
        let persisted = reopened
            .record(&account)
            .map_err(|err| TestCaseError::fail(format!("persisted lookup failed: {err}")))?;
        prop_assert_eq!(persisted, Some(record));
    }

    #[test]
    fn prop_opaque_overwrite_replaces_record_and_preserves_siblings(
        first_record in arb_record(),
        second_record in arb_record(),
        sibling_record in arb_record(),
    ) {
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("overwrite.redb");
        let primary = make_opaque("primary")?;
        let sibling = make_opaque("sibling")?;

        let db = Database::create(&path)
            .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?;
        let store = OpaqueAccountStore::new(Arc::new(db))
            .map_err(|err| TestCaseError::fail(format!("OpaqueAccountStore::new failed: {err}")))?;

        store
            .put(&primary, &first_record)
            .map_err(|err| TestCaseError::fail(format!("put primary 1 failed: {err}")))?;
        store
            .put(&sibling, &sibling_record)
            .map_err(|err| TestCaseError::fail(format!("put sibling failed: {err}")))?;
        store
            .put(&primary, &second_record)
            .map_err(|err| TestCaseError::fail(format!("put primary 2 failed: {err}")))?;

        let got_primary = store
            .record(&primary)
            .map_err(|err| TestCaseError::fail(format!("record primary failed: {err}")))?;
        let got_sibling = store
            .record(&sibling)
            .map_err(|err| TestCaseError::fail(format!("record sibling failed: {err}")))?;
        prop_assert_eq!(got_primary.as_ref(), Some(&second_record));
        prop_assert_eq!(got_sibling.as_ref(), Some(&sibling_record));
        drop(store);

        let reopened_db = Database::open(&path)
            .map_err(|err| TestCaseError::fail(format!("Database::open failed: {err}")))?;
        let reopened = OpaqueAccountStore::new(Arc::new(reopened_db))
            .map_err(|err| TestCaseError::fail(format!("reopen new failed: {err}")))?;
        prop_assert_eq!(
            reopened
                .record(&primary)
                .map_err(|err| TestCaseError::fail(format!("reopen primary failed: {err}")))?,
            Some(second_record)
        );
        prop_assert_eq!(
            reopened
                .record(&sibling)
                .map_err(|err| TestCaseError::fail(format!("reopen sibling failed: {err}")))?,
            Some(sibling_record)
        );
    }

    #[test]
    fn prop_opaque_batch_operations_match_btreemap_oracle(
        ops in prop::collection::vec((0u8..6, arb_record()), 1..16),
    ) {
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("batch.redb");
        let db = Database::create(&path)
            .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?;
        let store = OpaqueAccountStore::new(Arc::new(db))
            .map_err(|err| TestCaseError::fail(format!("OpaqueAccountStore::new failed: {err}")))?;

        let mut oracle: BTreeMap<String, OpaqueAccountRecord> = BTreeMap::new();
        for (slot, record) in ops {
            let name = format!("user{slot}");
            let account = make_opaque(&name)?;
            store
                .put(&account, &record)
                .map_err(|err| TestCaseError::fail(format!("put {name} failed: {err}")))?;
            oracle.insert(name, record);
        }

        for slot in 0u8..7 {
            let name = format!("user{slot}");
            let account = make_opaque(&name)?;
            let actual = store
                .record(&account)
                .map_err(|err| TestCaseError::fail(format!("record {name} failed: {err}")))?;
            prop_assert_eq!(actual.as_ref(), oracle.get(&name));
        }
        drop(store);

        let reopened_db = Database::open(&path)
            .map_err(|err| TestCaseError::fail(format!("Database::open failed: {err}")))?;
        let reopened = OpaqueAccountStore::new(Arc::new(reopened_db))
            .map_err(|err| TestCaseError::fail(format!("reopen new failed: {err}")))?;
        for slot in 0u8..7 {
            let name = format!("user{slot}");
            let account = make_opaque(&name)?;
            let actual = reopened
                .record(&account)
                .map_err(|err| TestCaseError::fail(format!("reopen {name} failed: {err}")))?;
            prop_assert_eq!(actual.as_ref(), oracle.get(&name));
        }
    }

    #[test]
    fn prop_oidc_accounts_always_rejected_on_put_and_record(
        host in "[a-z][a-z0-9]{0,11}",
        subject in "[a-z0-9]{1,16}",
        record in arb_record(),
    ) {
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("oidc.redb");
        let db = Database::create(&path)
            .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?;
        let store = OpaqueAccountStore::new(Arc::new(db))
            .map_err(|err| TestCaseError::fail(format!("OpaqueAccountStore::new failed: {err}")))?;

        let issuer = format!("https://{host}.example.com");
        let oidc = AuthAccount::oidc(&issuer, &subject)
            .map_err(|err| TestCaseError::fail(format!("AuthAccount::oidc failed: {err}")))?;

        prop_assert!(store.record(&oidc).is_err());
        prop_assert!(store.put(&oidc, &record).is_err());
        prop_assert!(store.record(&oidc).is_err());
    }

    #[test]
    fn prop_corrupt_short_or_truncated_table_rows_always_err(
        short_bytes in prop::collection::vec(any::<u8>(), 0..4),
        trailing_bytes in prop::collection::vec(any::<u8>(), 0..64),
        extra_needed in 1u32..=10_000,
    ) {
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("corrupt.redb");
        let db = Arc::new(
            Database::create(&path)
                .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?,
        );
        let store = OpaqueAccountStore::new(Arc::clone(&db))
            .map_err(|err| TestCaseError::fail(format!("OpaqueAccountStore::new failed: {err}")))?;

        let short_acct = make_opaque("shortrow")?;
        let trunc_acct = make_opaque("truncrow")?;

        let declared_len = u32::try_from(trailing_bytes.len())
            .unwrap_or(u32::MAX)
            .saturating_add(extra_needed);
        let mut truncated = Vec::with_capacity(4 + trailing_bytes.len());
        truncated.extend_from_slice(&declared_len.to_be_bytes());
        truncated.extend_from_slice(&trailing_bytes);

        let write_txn = db
            .begin_write()
            .map_err(|err| TestCaseError::fail(format!("begin_write failed: {err}")))?;
        {
            let mut table = write_txn
                .open_table(RAW_ACCOUNTS_TABLE)
                .map_err(|err| TestCaseError::fail(format!("open_table failed: {err}")))?;
            table
                .insert("shortrow", short_bytes.as_slice())
                .map_err(|err| TestCaseError::fail(format!("insert shortrow failed: {err}")))?;
            table
                .insert("truncrow", truncated.as_slice())
                .map_err(|err| TestCaseError::fail(format!("insert truncrow failed: {err}")))?;
        }
        write_txn
            .commit()
            .map_err(|err| TestCaseError::fail(format!("commit failed: {err}")))?;

        prop_assert!(store.record(&short_acct).is_err());
        prop_assert!(store.record(&trunc_acct).is_err());
    }

    #[test]
    fn prop_wire_layout_matches_u32_be_prefix_spec(
        account_name in "[a-z][a-z0-9]{0,15}",
        record in arb_record(),
    ) {
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("wire.redb");
        let db = Arc::new(
            Database::create(&path)
                .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?,
        );
        let store = OpaqueAccountStore::new(Arc::clone(&db))
            .map_err(|err| TestCaseError::fail(format!("OpaqueAccountStore::new failed: {err}")))?;
        let account = make_opaque(&account_name)?;

        store
            .put(&account, &record)
            .map_err(|err| TestCaseError::fail(format!("put failed: {err}")))?;

        let read_txn = db
            .begin_read()
            .map_err(|err| TestCaseError::fail(format!("begin_read failed: {err}")))?;
        let table = read_txn
            .open_table(RAW_ACCOUNTS_TABLE)
            .map_err(|err| TestCaseError::fail(format!("open_table failed: {err}")))?;
        let raw_entry = table
            .get(account_name.as_str())
            .map_err(|err| TestCaseError::fail(format!("table.get failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail(String::from("expected stored raw entry")))?;

        let expected_len = u32::try_from(record.password_file.len())
            .map_err(|err| TestCaseError::fail(format!("u32::try_from failed: {err}")))?;
        let mut expected = Vec::with_capacity(
            4usize
                .saturating_add(record.password_file.len())
                .saturating_add(record.wrapped_id_key.len()),
        );
        expected.extend_from_slice(&expected_len.to_be_bytes());
        expected.extend_from_slice(&record.password_file);
        expected.extend_from_slice(&record.wrapped_id_key);

        prop_assert_eq!(raw_entry.value(), expected.as_slice());
    }
}
