//! Cross-module property-based integration tests for `grant_authority`,
//! `grant_store`, and `device_delegations`.
//!
//! Validates:
//! - [`DeviceSet`] delegation folding: foreign signers (`RejectedForeignSigner`),
//!   self-as-device (`RejectedSelfAsDevice`), idempotent adds (`AlreadyAuthorised`),
//!   exact revoke transitions, `device_count` accuracy, and `remove_account` cleanup.
//! - [`GrantStore`] persistence across redb save/load/reopen and [`identity_key`]
//!   hex determinism.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeSet;

use id_grants::GrantSet;
use id_store::device_delegations::{DelegationOutcome, DeviceDelegation, DeviceSet};
use id_store::grant_authority::identity_key;
use id_store::grant_store::GrantStore;
use proptest::prelude::*;
use tempfile::tempdir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `DeviceSet::apply` must enforce account-only signing, reject self-as-device,
    /// track exact authorized device membership, and clear on `remove_account`.
    #[test]
    fn prop_device_set_delegation_lifecycle(
        ops in prop::collection::vec((0u8..5u8, any::<bool>(), any::<bool>()), 1..=20),
    ) {
        let account = "acct-root";
        let mut set = DeviceSet::new(account);
        let mut model: BTreeSet<String> = BTreeSet::new();

        // Self-as-device must always be rejected.
        let self_del = DeviceDelegation::add("ev-self", account, account, account);
        prop_assert_eq!(set.apply(&self_del), DelegationOutcome::RejectedSelfAsDevice);

        for (idx, (dev_id, is_add, valid_signer)) in ops.into_iter().enumerate() {
            let device = format!("dev-{dev_id}");
            let signer = if valid_signer { account } else { "foreign-signer" };
            let ev_id = format!("ev-{idx}");
            let del = if is_add {
                DeviceDelegation::add(ev_id, account, &device, signer)
            } else {
                DeviceDelegation::revoke(ev_id, account, &device, signer)
            };

            let outcome = set.apply(&del);
            if !valid_signer {
                prop_assert_eq!(outcome, DelegationOutcome::RejectedForeignSigner);
            } else if is_add {
                if model.insert(device.clone()) {
                    prop_assert_eq!(outcome, DelegationOutcome::Added);
                } else {
                    prop_assert_eq!(outcome, DelegationOutcome::AlreadyAuthorised);
                }
            } else if model.remove(&device) {
                prop_assert_eq!(outcome, DelegationOutcome::Revoked);
            } else {
                prop_assert_eq!(outcome, DelegationOutcome::NotAuthorised);
            }

            prop_assert_eq!(set.device_count(), model.len());
            for d in 0u8..5u8 {
                let name = format!("dev-{d}");
                prop_assert_eq!(set.is_authorised(&name), model.contains(&name));
            }
        }

        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
        for d in 0u8..5u8 {
            prop_assert!(!set.is_authorised(&format!("dev-{d}")), "assertion failed");
        }
    }

    /// `GrantStore` must persist per-owner `GrantSet`s across redb reopen and
    /// `identity_key` must produce deterministic 64-char lowercase hex.
    #[test]
    fn prop_grant_store_reopen_and_identity_key(
        owner_a in any::<[u8; 32]>(),
        owner_b in any::<[u8; 32]>(),
    ) {
        let hex_a = identity_key(owner_a);
        prop_assert_eq!(hex_a.len(), 64);
        prop_assert_eq!(hex_a, hex::encode(owner_a));

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("grants.redb");
        {
            let store = GrantStore::open(&db_path).unwrap();
            store.save(owner_a, &GrantSet::default()).unwrap();
            store.save(owner_b, &GrantSet::default()).unwrap();
        }
        let reopened = GrantStore::open(&db_path).unwrap();
        prop_assert_eq!(reopened.load(owner_a).unwrap(), GrantSet::default());
        prop_assert_eq!(reopened.load(owner_b).unwrap(), GrantSet::default());
        let owners = reopened.owners().unwrap();
        prop_assert!(owners.contains(&identity_key(owner_a)), "assertion failed");
        prop_assert!(owners.contains(&identity_key(owner_b)), "assertion failed");
    }
}
