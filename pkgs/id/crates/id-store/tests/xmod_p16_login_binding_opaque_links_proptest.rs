//! Phase 16 Part 1 cross-module property-based tests for `login_binding`,
//! `opaque_accounts`, and `related_links` (`Refs #4405`).
//!
//! Validates:
//! - [`OpaqueAccountStore`] redb persistence, overwrite isolation, and OIDC rejection.
//! - [`LoginBindingStore`] redb table initialization and empty-registry snapshot invariants.
//! - [`PathRef`] validation, normalization comparison, and traversal/leading-slash rejection.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::sync::Arc;

use id_core::login_binding::{AuthAccount, RecoveryThreshold};
use id_core::opaque_login::OpaqueAccountRecord;
use id_store::login_binding::LoginBindingStore;
use id_store::opaque_accounts::OpaqueAccountStore;
use id_store::related_links::{PathComparison, PathRef};
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

struct DenyRecovery;

impl RecoveryThreshold for DenyRecovery {
    fn authorises(
        &self,
        _account: &AuthAccount,
        _statement_hash: &[u8; 32],
        _proof: &[u8],
    ) -> bool {
        false
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `OpaqueAccountStore` must persist records across redb reopen, isolate distinct
    /// accounts, and reject OIDC account pointers; `LoginBindingStore` must initialize
    /// cleanly and return `None` for unbound accounts.
    #[test]
    fn opaque_account_and_login_binding_store_reopen_invariants(
        acct_a in "[a-z][a-z0-9_-]{1,16}",
        acct_b in "[a-z][a-z0-9_-]{1,16}",
        pw_1 in prop::collection::vec(any::<u8>(), 0..128),
        key_1 in prop::collection::vec(any::<u8>(), 0..128),
        oidc_sub in "[a-z0-9]{4,16}",
    ) {
        prop_assume!(acct_a != acct_b);
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("p16-login.redb");

        let a = AuthAccount::opaque(&acct_a).unwrap();
        let b = AuthAccount::opaque(&acct_b).unwrap();
        let oidc = AuthAccount::oidc("https://idp.example", &oidc_sub).unwrap();
        let rec = OpaqueAccountRecord {
            password_file: pw_1,
            wrapped_id_key: key_1,
        };

        {
            let db = Arc::new(Database::create(&db_path).unwrap());
            let opaque_store = OpaqueAccountStore::new(Arc::clone(&db)).unwrap();
            let binding_store = LoginBindingStore::new(db).unwrap();

            prop_assert!(opaque_store.record(&oidc).is_err());
            prop_assert!(opaque_store.put(&oidc, &rec).is_err());
            opaque_store.put(&a, &rec).unwrap();
            prop_assert_eq!(opaque_store.record(&a).unwrap(), Some(rec.clone()));
            prop_assert_eq!(opaque_store.record(&b).unwrap(), None);

            prop_assert!(binding_store.binding(&a, &DenyRecovery).unwrap().is_none());
            let snap = binding_store.registry_snapshot(&DenyRecovery).unwrap();
            prop_assert!(snap.binding(&a).is_none());
        }

        let reopened_db = Arc::new(Database::open(&db_path).unwrap());
        let opaque_reopened = OpaqueAccountStore::new(Arc::clone(&reopened_db)).unwrap();
        let binding_reopened = LoginBindingStore::new(reopened_db).unwrap();
        prop_assert_eq!(opaque_reopened.record(&a).unwrap(), Some(rec));
        prop_assert_eq!(opaque_reopened.record(&b).unwrap(), None);
        prop_assert!(binding_reopened.binding(&a, &DenyRecovery).unwrap().is_none());
    }

    /// `PathRef` must accept clean relative paths, satisfy reflexive equality under
    /// `Exact` and `Nfc`, and reject leading slashes or parent traversal segments.
    #[test]
    fn related_links_path_ref_bounds_and_traversal_rejection(
        seg1 in "[a-z0-9_-]{1,12}",
        seg2 in "[a-z0-9_-]{1,12}",
    ) {
        let valid = format!("{seg1}/{seg2}");
        let p = PathRef::new(&valid).unwrap();
        prop_assert_eq!(p.as_str(), valid.as_str());
        prop_assert!(p.same_target(&p, PathComparison::Exact));
        prop_assert!(p.same_target(&p, PathComparison::Nfc));

        { let __pa = PathRef::new(&format!("/{seg1}")).is_err(); prop_assert!(__pa); };
        { let __pa = PathRef::new(&format!("{seg1}/../{seg2}")).is_err(); prop_assert!(__pa); };
        prop_assert!(PathRef::new("").is_err());
    }
}
