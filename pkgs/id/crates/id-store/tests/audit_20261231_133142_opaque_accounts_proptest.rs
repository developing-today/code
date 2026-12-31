//! Property-based tests for `id_store::opaque_accounts::OpaqueAccountStore`:
//! framed binary persistence round-trips across reopen, overwrite isolation
//! across peer accounts, non-OPAQUE (`AuthAccount::Oidc`) rejection, and
//! fail-closed decoding on truncated or length-mismatched rows (Refs #13710).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use id_core::login_binding::AuthAccount;
use id_core::opaque_login::OpaqueAccountRecord;
use id_store::opaque_accounts::OpaqueAccountStore;
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use tempfile::tempdir;

const RAW_ACCOUNTS_TABLE: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("login_opaque_accounts_v1");

fn err_case(err: impl fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn account_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,20}"
}

fn record_strategy() -> impl Strategy<Value = OpaqueAccountRecord> {
    (
        proptest::collection::vec(any::<u8>(), 0..128),
        proptest::collection::vec(any::<u8>(), 0..128),
    )
        .prop_map(|(password_file, wrapped_id_key)| OpaqueAccountRecord {
            password_file,
            wrapped_id_key,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_put_record_roundtrip_and_reopen_persistence(
        id in account_id_strategy(),
        other_id in account_id_strategy(),
        rec in record_strategy(),
    ) {
        prop_assume!(id != other_id);
        let dir = tempdir().map_err(err_case)?;
        let db_path = dir.path().join("opaque.redb");

        let account = AuthAccount::opaque(&id).map_err(err_case)?;
        let peer = AuthAccount::opaque(&other_id).map_err(err_case)?;

        {
            let db = Arc::new(Database::create(&db_path).map_err(err_case)?);
            let store = OpaqueAccountStore::new(db).map_err(err_case)?;
            prop_assert_eq!(store.record(&account).map_err(err_case)?, None);
            store.put(&account, &rec).map_err(err_case)?;
            prop_assert_eq!(store.record(&account).map_err(err_case)?, Some(rec.clone()));
            prop_assert_eq!(store.record(&peer).map_err(err_case)?, None);
        }

        let reopened_db = Arc::new(Database::open(&db_path).map_err(err_case)?);
        let reopened = OpaqueAccountStore::new(reopened_db).map_err(err_case)?;
        prop_assert_eq!(reopened.record(&account).map_err(err_case)?, Some(rec));
        prop_assert_eq!(reopened.record(&peer).map_err(err_case)?, None);
    }

    #[test]
    fn prop_overwrite_isolation_matches_btree_model(
        ops in proptest::collection::vec(
            (prop_oneof![Just("alice"), Just("bob"), Just("carol")], record_strategy()),
            1..20,
        )
    ) {
        let dir = tempdir().map_err(err_case)?;
        let db = Arc::new(Database::create(dir.path().join("model.redb")).map_err(err_case)?);
        let store = OpaqueAccountStore::new(db).map_err(err_case)?;
        let mut model: BTreeMap<&str, OpaqueAccountRecord> = BTreeMap::new();

        for (name, rec) in ops {
            let acct = AuthAccount::opaque(name).map_err(err_case)?;
            store.put(&acct, &rec).map_err(err_case)?;
            model.insert(name, rec);

            for candidate in ["alice", "bob", "carol"] {
                let probe = AuthAccount::opaque(candidate).map_err(err_case)?;
                let actual = store.record(&probe).map_err(err_case)?;
                prop_assert_eq!(actual.as_ref(), model.get(candidate));
            }
        }
    }

    #[test]
    fn prop_oidc_accounts_rejected_without_mutating_opaque_rows(
        opaque_id in account_id_strategy(),
        subject in "[a-z0-9]{1,16}",
        rec in record_strategy(),
    ) {
        let dir = tempdir().map_err(err_case)?;
        let db = Arc::new(Database::create(dir.path().join("oidc.redb")).map_err(err_case)?);
        let store = OpaqueAccountStore::new(db).map_err(err_case)?;

        let opaque = AuthAccount::opaque(&opaque_id).map_err(err_case)?;
        let oidc = AuthAccount::oidc("https://issuer.example", &subject).map_err(err_case)?;

        store.put(&opaque, &rec).map_err(err_case)?;
        prop_assert!(store.put(&oidc, &rec).is_err());
        prop_assert!(store.record(&oidc).is_err());
        prop_assert_eq!(store.record(&opaque).map_err(err_case)?, Some(rec));
    }

    #[test]
    fn prop_corrupt_framed_bytes_rejected_fail_closed(
        id in account_id_strategy(),
        short_raw in proptest::collection::vec(any::<u8>(), 0..4),
        claimed_len in 1u32..512u32,
        tail_delta in 1usize..=64usize,
    ) {
        let dir = tempdir().map_err(err_case)?;
        let db = Arc::new(Database::create(dir.path().join("corrupt.redb")).map_err(err_case)?);
        let store = OpaqueAccountStore::new(Arc::clone(&db)).map_err(err_case)?;
        let acct = AuthAccount::opaque(&id).map_err(err_case)?;

        // Case 1: fewer than 4 header bytes.
        {
            let tx = db.begin_write().map_err(err_case)?;
            {
                let mut table = tx.open_table(RAW_ACCOUNTS_TABLE).map_err(err_case)?;
                table.insert(id.as_str(), short_raw.as_slice()).map_err(err_case)?;
            }
            tx.commit().map_err(err_case)?;
        }
        prop_assert!(store.record(&acct).is_err());

        // Case 2: 4-byte length prefix exceeds remaining payload bytes.
        let claimed_usize = usize::try_from(claimed_len).map_err(err_case)?;
        let actual_tail = claimed_usize.saturating_sub(tail_delta.min(claimed_usize));
        if actual_tail < claimed_usize {
            let mut framed = Vec::with_capacity(4 + actual_tail);
            framed.extend_from_slice(&claimed_len.to_be_bytes());
            framed.resize(4 + actual_tail, 0xAB);
            {
                let tx = db.begin_write().map_err(err_case)?;
                {
                    let mut table = tx.open_table(RAW_ACCOUNTS_TABLE).map_err(err_case)?;
                    table.insert(id.as_str(), framed.as_slice()).map_err(err_case)?;
                }
                tx.commit().map_err(err_case)?;
            }
            prop_assert!(store.record(&acct).is_err());
        }
    }
}
