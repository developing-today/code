//! Pass 4 property-based audit suite for `id_store::opaque_accounts` (run `135821`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-30T13:58:21Z
//! - Local timestamp: 2026-12-30T07:58:21-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-30T13:58:21Z|2026-12-30T07:58:21-06:00`
//! - Refs: #13710
//!
//! Invariants covered:
//! 1. Arbitrary `password_file` and `wrapped_id_key` byte payloads round-trip losslessly across
//!    `put`, `record`, overwrites, and database reopen.
//! 2. Multi-account isolation matches a reference `BTreeMap<String, OpaqueAccountRecord>` model.
//! 3. Non-OPAQUE (`AuthAccount::Oidc`) accounts are rejected fail-closed on both `put` and `record`.
//! 4. Truncated (<4 bytes) or length-overflowed raw redb table rows fail closed on `record`.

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

fn err_case(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn acct_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,20}"
}

fn record_strategy() -> impl Strategy<Value = OpaqueAccountRecord> {
    (
        prop::collection::vec(any::<u8>(), 0..=192),
        prop::collection::vec(any::<u8>(), 0..=192),
    )
        .prop_map(|(password_file, wrapped_id_key)| OpaqueAccountRecord {
            password_file,
            wrapped_id_key,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_model_equivalence_overwrites_and_reopen_durability(
        ops in prop::collection::vec((acct_id_strategy(), record_strategy()), 1..=20),
        missing_id in "missing_[a-z0-9]{2,10}",
    ) {
        let dir = tempdir().map_err(err_case)?;
        let db_path = dir.path().join("opaque.redb");
        let mut model: BTreeMap<String, OpaqueAccountRecord> = BTreeMap::new();

        {
            let db = Arc::new(Database::create(&db_path).map_err(err_case)?);
            let store = OpaqueAccountStore::new(db).map_err(err_case)?;
            prop_assert_eq!(format!("{store:?}"), "OpaqueAccountStore { .. }");

            for (id, rec) in &ops {
                let acct = AuthAccount::Opaque {
                    account_id: id.clone(),
                };
                store.put(&acct, rec).map_err(err_case)?;
                model.insert(id.clone(), rec.clone());

                let got = store.record(&acct).map_err(err_case)?;
                prop_assert_eq!(got.as_ref(), Some(rec));
            }

            let absent = AuthAccount::Opaque {
                account_id: missing_id.clone(),
            };
            prop_assert_eq!(store.record(&absent).map_err(err_case)?, None);
        }

        // Reopen database and verify every persisted account matches the model.
        let reopened_db = Arc::new(Database::open(&db_path).map_err(err_case)?);
        let reopened = OpaqueAccountStore::new(reopened_db).map_err(err_case)?;
        for (id, expected) in &model {
            let acct = AuthAccount::Opaque {
                account_id: id.clone(),
            };
            let got = reopened.record(&acct).map_err(err_case)?;
            prop_assert_eq!(got.as_ref(), Some(expected));
        }
    }

    #[test]
    fn prop_oidc_accounts_rejected_fail_closed(
        issuer in "https://[a-z]{2,10}[.]example[.]test",
        subject in "[a-z0-9_-]{2,20}",
        rec in record_strategy(),
    ) {
        let dir = tempdir().map_err(err_case)?;
        let db = Arc::new(Database::create(dir.path().join("oidc.redb")).map_err(err_case)?);
        let store = OpaqueAccountStore::new(db).map_err(err_case)?;

        // AuthAccount::Oidc carries subject_hash on current production
        // (id-core login_binding.rs:152-159); the production constructor
        // AuthAccount::oidc computes the domain-separated SHA-256.
        let oidc = AuthAccount::oidc(&issuer, &subject)
            .map_err(|err| TestCaseError::fail(format!("oidc account: {err}")))?;
        prop_assert!(store.put(&oidc, &rec).is_err());
        prop_assert!(store.record(&oidc).is_err());
    }

    #[test]
    fn prop_corrupt_raw_rows_fail_closed(
        id in acct_id_strategy(),
        short_bytes in prop::collection::vec(any::<u8>(), 0..=3),
        payload in prop::collection::vec(any::<u8>(), 0..=32),
        extra_len in 1u32..=64u32,
    ) {
        let dir = tempdir().map_err(err_case)?;
        let db = Arc::new(Database::create(dir.path().join("corrupt.redb")).map_err(err_case)?);
        let store = OpaqueAccountStore::new(Arc::clone(&db)).map_err(err_case)?;
        let acct = AuthAccount::Opaque {
            account_id: id.clone(),
        };

        // Case 1: fewer than 4 header bytes.
        {
            let tx = db.begin_write().map_err(err_case)?;
            {
                let mut tbl = tx.open_table(RAW_ACCOUNTS).map_err(err_case)?;
                tbl.insert(id.as_str(), short_bytes.as_slice()).map_err(err_case)?;
            }
            tx.commit().map_err(err_case)?;
        }
        prop_assert!(store.record(&acct).is_err());

        // Case 2: declared password_file length exceeds remaining slice length.
        let declared_len = u32::try_from(payload.len())
            .map_err(err_case)?
            .saturating_add(extra_len);
        let mut malformed = Vec::with_capacity(4 + payload.len());
        malformed.extend_from_slice(&declared_len.to_be_bytes());
        malformed.extend_from_slice(&payload);
        {
            let tx = db.begin_write().map_err(err_case)?;
            {
                let mut tbl = tx.open_table(RAW_ACCOUNTS).map_err(err_case)?;
                tbl.insert(id.as_str(), malformed.as_slice()).map_err(err_case)?;
            }
            tx.commit().map_err(err_case)?;
        }
        prop_assert!(store.record(&acct).is_err());
    }
}
