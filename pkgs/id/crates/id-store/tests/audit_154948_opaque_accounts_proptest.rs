//! Property-based audit suite for `id_store::opaque_accounts` (run 154948).
//!
//! Validates `OpaqueAccountStore` persistence round-trips across arbitrary
//! `password_file` and `wrapped_id_key` byte payloads, multi-account isolation,
//! atomic overwrites, reopen durability, and non-OPAQUE (`AuthAccount::oidc`) rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::Arc;

use id_core::login_binding::AuthAccount;
use id_core::opaque_login::OpaqueAccountRecord;
use id_store::opaque_accounts::OpaqueAccountStore;
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

fn account_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Arbitrary `password_file` and `wrapped_id_key` payloads round-trip cleanly across reopen.
    #[test]
    fn opaque_records_round_trip_and_survive_reopen(
        acct in account_id_strategy(),
        password_file in prop::collection::vec(any::<u8>(), 0..256),
        wrapped_id_key in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("opaque_rt.redb");
        let account = AuthAccount::opaque(&acct).unwrap();
        let expected = OpaqueAccountRecord {
            password_file,
            wrapped_id_key,
        };

        {
            let store = OpaqueAccountStore::new(Arc::new(Database::create(&path).unwrap())).unwrap();
            prop_assert_eq!(store.record(&account).unwrap(), None);
            store.put(&account, &expected).unwrap();
            prop_assert_eq!(store.record(&account).unwrap(), Some(expected.clone()));
            let debug_repr = format!("{store:?}");
            prop_assert!(debug_repr.contains("OpaqueAccountStore"));
        }

        let reopened = OpaqueAccountStore::new(Arc::new(Database::open(&path).unwrap())).unwrap();
        prop_assert_eq!(reopened.record(&account).unwrap(), Some(expected));
    }

    /// Multiple accounts remain isolated and overwrites match a last-write-wins map oracle.
    #[test]
    fn opaque_store_isolates_accounts_and_overwrites_match_oracle(
        ops in prop::collection::vec(
            (
                0u8..8,
                prop::collection::vec(any::<u8>(), 0..64),
                prop::collection::vec(any::<u8>(), 0..64),
            ),
            1..24,
        )
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("opaque_iso.redb");
        let store = OpaqueAccountStore::new(Arc::new(Database::create(&path).unwrap())).unwrap();
        let mut oracle: BTreeMap<u8, OpaqueAccountRecord> = BTreeMap::new();

        for (idx, password_file, wrapped_id_key) in ops {
            let account = AuthAccount::opaque(&format!("user-{idx}")).unwrap();
            let rec = OpaqueAccountRecord {
                password_file,
                wrapped_id_key,
            };
            store.put(&account, &rec).unwrap();
            oracle.insert(idx, rec);
        }

        for idx in 0u8..10 {
            let account = AuthAccount::opaque(&format!("user-{idx}")).unwrap();
            prop_assert_eq!(store.record(&account).unwrap(), oracle.get(&idx).cloned());
        }
    }

    /// Non-OPAQUE (`AuthAccount::oidc`) accounts are rejected on both `record` and `put`.
    #[test]
    fn opaque_store_rejects_oidc_accounts_without_mutating_state(
        sub in "[a-zA-Z0-9_-]{1,24}",
        pw in prop::collection::vec(any::<u8>(), 0..32),
        wrapped in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("opaque_oidc.redb");
        let store = OpaqueAccountStore::new(Arc::new(Database::create(&path).unwrap())).unwrap();

        let valid = AuthAccount::opaque("baseline").unwrap();
        let baseline_rec = OpaqueAccountRecord {
            password_file: pw.clone(),
            wrapped_id_key: wrapped.clone(),
        };
        store.put(&valid, &baseline_rec).unwrap();

        let oidc = AuthAccount::oidc("https://issuer.example.test", &sub).unwrap();
        prop_assert!(store.record(&oidc).is_err());
        prop_assert!(store.put(&oidc, &baseline_rec).is_err());
        prop_assert_eq!(store.record(&valid).unwrap(), Some(baseline_rec));
    }
}
