//! Property-based audit suite for `id_store::device_delegations`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime only exposes generic name `Gemini`)
//! - UTC timestamp: 2026-12-24T21:39:56Z
//! - Local timestamp: 2026-12-24T15:39:56-06:00 (America/Chicago)
//! - Target module: `pkgs/id/crates/id-store/src/device_delegations.rs`
//!
//! Invariants covered:
//! 1. Foreign-signer and self-as-device delegations are always rejected without
//!    mutating `DeviceSet`.
//! 2. Arbitrary sequences of `Add` and `Revoke` delegations match a reference
//!    `BTreeSet<String>` model with exact idempotent outcomes.
//! 3. `remove_account` atomically clears all authorized devices and allows
//!    clean subsequent re-authorization.
//! 4. `DeviceDelegation` and `DeviceDelegationKind` round-trip losslessly
//!    through `serde_json` with snake_case kind tags.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum Op {
    Add { device_idx: usize, foreign: bool },
    Revoke { device_idx: usize, foreign: bool },
    RemoveAccount,
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0usize..8, any::<bool>()).prop_map(|(device_idx, foreign)| Op::Add {
            device_idx,
            foreign,
        }),
        (0usize..8, any::<bool>()).prop_map(|(device_idx, foreign)| Op::Revoke {
            device_idx,
            foreign,
        }),
        Just(Op::RemoveAccount),
    ]
}

fn id_token_strategy() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-z0-9_-]{3,16}").unwrap()
}

proptest! {
    #[test]
    fn foreign_signer_and_self_device_are_always_rejected_without_mutation(
        account in id_token_strategy(),
        device in id_token_strategy(),
        foreign_suffix in "[a-z0-9]{1,4}",
        is_add in any::<bool>(),
    ) {
        let mut set = DeviceSet::new(account.clone());
        let foreign_signer = format!("{account}-{foreign_suffix}");
        let foreign_delegation = if is_add {
            DeviceDelegation::add("evt-foreign", account.clone(), device.clone(), foreign_signer)
        } else {
            DeviceDelegation::revoke("evt-foreign", account.clone(), device.clone(), foreign_signer)
        };
        prop_assert!(!foreign_delegation.is_account_signed());
        prop_assert_eq!(set.apply(&foreign_delegation), DelegationOutcome::RejectedForeignSigner);
        prop_assert_eq!(set.device_count(), 0);
        prop_assert!(!set.is_authorised(&device));

        let self_delegation = if is_add {
            DeviceDelegation::add("evt-self", account.clone(), account.clone(), account.clone())
        } else {
            DeviceDelegation::revoke("evt-self", account.clone(), account.clone(), account.clone())
        };
        prop_assert!(self_delegation.is_account_signed());
        prop_assert_eq!(set.apply(&self_delegation), DelegationOutcome::RejectedSelfAsDevice);
        prop_assert_eq!(set.device_count(), 0);
    }

    #[test]
    fn sequence_of_delegations_matches_reference_btreeset_model(
        ops in prop::collection::vec(op_strategy(), 1..=64),
    ) {
        let account = "acct-root".to_owned();
        let foreign = "acct-mallory".to_owned();
        let pool: Vec<String> = (0..8).map(|i| format!("dev-{i}")).collect();

        let mut set = DeviceSet::new(account.clone());
        let mut model: BTreeSet<String> = BTreeSet::new();

        for (step, op) in ops.into_iter().enumerate() {
            let evt = format!("evt-{step}");
            match op {
                Op::Add { device_idx, foreign: is_foreign } => {
                    let device = pool[device_idx].clone();
                    let signer = if is_foreign { foreign.clone() } else { account.clone() };
                    let delegation = DeviceDelegation::add(evt, account.clone(), device.clone(), signer);
                    let outcome = set.apply(&delegation);
                    if is_foreign {
                        prop_assert_eq!(outcome, DelegationOutcome::RejectedForeignSigner);
                    } else if model.insert(device) {
                        prop_assert_eq!(outcome, DelegationOutcome::Added);
                    } else {
                        prop_assert_eq!(outcome, DelegationOutcome::AlreadyAuthorised);
                    }
                }
                Op::Revoke { device_idx, foreign: is_foreign } => {
                    let device = pool[device_idx].clone();
                    let signer = if is_foreign { foreign.clone() } else { account.clone() };
                    let delegation = DeviceDelegation::revoke(evt, account.clone(), device.clone(), signer);
                    let outcome = set.apply(&delegation);
                    if is_foreign {
                        prop_assert_eq!(outcome, DelegationOutcome::RejectedForeignSigner);
                    } else if model.remove(&device) {
                        prop_assert_eq!(outcome, DelegationOutcome::Revoked);
                    } else {
                        prop_assert_eq!(outcome, DelegationOutcome::NotAuthorised);
                    }
                }
                Op::RemoveAccount => {
                    set.remove_account();
                    model.clear();
                }
            }

            prop_assert_eq!(set.device_count(), model.len());
            prop_assert_eq!(&set.devices, &model);
            for dev in &pool {
                prop_assert_eq!(set.is_authorised(dev), model.contains(dev));
            }
        }
    }

    #[test]
    fn remove_account_clears_all_devices_and_allows_clean_readd(
        device_indices in prop::collection::btree_set(0usize..12, 1..=8),
    ) {
        let account = "acct-alpha".to_owned();
        let mut set = DeviceSet::new(account.clone());

        for idx in &device_indices {
            let dev = format!("device-{idx}");
            let add = DeviceDelegation::add(format!("add-{idx}"), account.clone(), dev, account.clone());
            prop_assert_eq!(set.apply(&add), DelegationOutcome::Added);
        }
        prop_assert_eq!(set.device_count(), device_indices.len());

        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
        for idx in &device_indices {
            let dev = format!("device-{idx}");
            prop_assert!(!set.is_authorised(&dev));
            let readd = DeviceDelegation::add(format!("readd-{idx}"), account.clone(), dev.clone(), account.clone());
            prop_assert_eq!(set.apply(&readd), DelegationOutcome::Added);
            prop_assert!(set.is_authorised(&dev));
        }
    }

    #[test]
    fn device_delegation_serde_json_roundtrip(
        event_id in id_token_strategy(),
        account in id_token_strategy(),
        device in id_token_strategy(),
        signer in id_token_strategy(),
        is_add in any::<bool>(),
    ) {
        let delegation = if is_add {
            DeviceDelegation::add(event_id, account, device, signer)
        } else {
            DeviceDelegation::revoke(event_id, account, device, signer)
        };
        let json = serde_json::to_string(&delegation).unwrap();
        let expected_tag = match delegation.kind {
            DeviceDelegationKind::Add => "\"add\"",
            DeviceDelegationKind::Revoke => "\"revoke\"",
        };
        prop_assert!(json.contains(expected_tag));
        let parsed: DeviceDelegation = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(parsed, delegation);
    }
}
