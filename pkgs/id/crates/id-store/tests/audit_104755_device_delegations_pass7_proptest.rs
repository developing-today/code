//! Pass 7 Batch 4 (`104755`) integration property tests for
//! `id_store::device_delegations` (`Refs #4405`, `Refs #8750`).

use std::collections::BTreeSet;

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use proptest::prelude::*;

fn key_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("acct-main".to_owned()),
        Just("acct-other".to_owned()),
        Just("dev-laptop".to_owned()),
        Just("dev-phone".to_owned()),
        Just("dev-tablet".to_owned()),
        "[a-z]{3,8}-[0-9]{1,3}".prop_map(|s| s),
    ]
}

fn delegation_strategy() -> impl Strategy<Value = DeviceDelegation> {
    (
        "evt-[0-9]{1,4}",
        key_strategy(),
        key_strategy(),
        key_strategy(),
        any::<bool>(),
    )
        .prop_map(|(event_id, account, device, signer, is_add)| {
            if is_add {
                DeviceDelegation::add(event_id, account, device, signer)
            } else {
                DeviceDelegation::revoke(event_id, account, device, signer)
            }
        })
}

proptest! {
    #[test]
    fn device_set_fold_matches_reference_model_and_count_invariants(
        account in key_strategy(),
        delegations in prop::collection::vec(delegation_strategy(), 0..60),
    ) {
        let mut set = DeviceSet::new(account.clone());
        let mut model: BTreeSet<String> = BTreeSet::new();

        for del in &delegations {
            prop_assert_eq!(del.is_account_signed(), del.signer == del.account);
            let outcome = set.apply(del);

            let expected_outcome = if del.account != account || del.signer != del.account {
                DelegationOutcome::RejectedForeignSigner
            } else if del.device == account {
                DelegationOutcome::RejectedSelfAsDevice
            } else {
                match del.kind {
                    DeviceDelegationKind::Add => {
                        if model.insert(del.device.clone()) {
                            DelegationOutcome::Added
                        } else {
                            DelegationOutcome::AlreadyAuthorised
                        }
                    }
                    DeviceDelegationKind::Revoke => {
                        if model.remove(&del.device) {
                            DelegationOutcome::Revoked
                        } else {
                            DelegationOutcome::NotAuthorised
                        }
                    }
                }
            };

            prop_assert_eq!(outcome, expected_outcome);
            prop_assert_eq!(set.device_count(), model.len());
            prop_assert!(!set.is_authorised(&account));
            prop_assert_eq!(set.is_authorised(&del.device), model.contains(&del.device));
        }

        prop_assert_eq!(&set.devices, &model);
    }

    #[test]
    fn device_set_add_and_revoke_are_idempotent(
        account in "acct-[a-z0-9]{1,8}",
        device in "dev-[a-z0-9]{1,8}",
        repeats in 1usize..6,
    ) {
        let mut set = DeviceSet::new(account.clone());
        let add_del = DeviceDelegation::add("evt-add", account.clone(), device.clone(), account.clone());
        let rev_del = DeviceDelegation::revoke("evt-rev", account.clone(), device.clone(), account);

        prop_assert_eq!(set.apply(&add_del), DelegationOutcome::Added);
        for _ in 0..repeats {
            prop_assert_eq!(set.apply(&add_del), DelegationOutcome::AlreadyAuthorised);
            prop_assert_eq!(set.device_count(), 1);
            prop_assert!(set.is_authorised(&device));
        }

        prop_assert_eq!(set.apply(&rev_del), DelegationOutcome::Revoked);
        for _ in 0..repeats {
            prop_assert_eq!(set.apply(&rev_del), DelegationOutcome::NotAuthorised);
            prop_assert_eq!(set.device_count(), 0);
            prop_assert!(!set.is_authorised(&device));
        }
    }

    #[test]
    fn device_set_foreign_signer_wrong_account_and_self_device_never_mutate(
        account in "acct-[a-z0-9]{1,8}",
        other_account in "other-[a-z0-9]{1,8}",
        foreign_signer in "foreign-[a-z0-9]{1,8}",
        existing_devices in prop::collection::btree_set("dev-[a-z0-9]{1,8}", 0..8),
        is_add in any::<bool>(),
    ) {
        let mut set = DeviceSet::new(account.clone());
        for dev in &existing_devices {
            let add = DeviceDelegation::add("evt-init", account.clone(), dev.clone(), account.clone());
            prop_assert_eq!(set.apply(&add), DelegationOutcome::Added);
        }
        let snapshot = set.clone();

        let mk = |acct: &str, dev: &str, signer: &str| {
            if is_add {
                DeviceDelegation::add("evt-bad", acct, dev, signer)
            } else {
                DeviceDelegation::revoke("evt-bad", acct, dev, signer)
            }
        };

        let foreign = mk(&account, "dev-target", &foreign_signer);
        prop_assert_eq!(set.apply(&foreign), DelegationOutcome::RejectedForeignSigner);
        prop_assert_eq!(&set, &snapshot);

        let wrong_acct = mk(&other_account, "dev-target", &other_account);
        prop_assert_eq!(set.apply(&wrong_acct), DelegationOutcome::RejectedForeignSigner);
        prop_assert_eq!(&set, &snapshot);

        let self_dev = mk(&account, &account, &account);
        prop_assert_eq!(set.apply(&self_dev), DelegationOutcome::RejectedSelfAsDevice);
        prop_assert_eq!(&set, &snapshot);
    }

    #[test]
    fn device_set_remove_account_clears_all_devices(
        account in "acct-[a-z0-9]{1,8}",
        devices in prop::collection::btree_set("dev-[a-z0-9]{1,8}", 0..16),
    ) {
        let mut set = DeviceSet::new(account.clone());
        for dev in &devices {
            let add = DeviceDelegation::add("evt-add", account.clone(), dev.clone(), account.clone());
            let _ = set.apply(&add);
        }
        prop_assert_eq!(set.device_count(), devices.len());

        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
        for dev in &devices {
            prop_assert!(!set.is_authorised(dev));
        }
    }

    #[test]
    fn device_delegation_and_set_json_roundtrip_and_deny_unknown_fields(
        del in delegation_strategy(),
        account in "acct-[a-z0-9]{1,8}",
        devices in prop::collection::btree_set("dev-[a-z0-9]{1,8}", 0..6),
    ) {
        let del_json = serde_json::to_string(&del)
            .map_err(|e| TestCaseError::fail(format!("serialize delegation failed: {e}")))?;
        let del_back: DeviceDelegation = serde_json::from_str(&del_json)
            .map_err(|e| TestCaseError::fail(format!("deserialize delegation failed: {e}")))?;
        prop_assert_eq!(del_back, del);

        let mut set = DeviceSet::new(account);
        set.devices = devices;
        let set_json = serde_json::to_string(&set)
            .map_err(|e| TestCaseError::fail(format!("serialize set failed: {e}")))?;
        let set_back: DeviceSet = serde_json::from_str(&set_json)
            .map_err(|e| TestCaseError::fail(format!("deserialize set failed: {e}")))?;
        prop_assert_eq!(set_back, set);

        let mut del_val: serde_json::Value = serde_json::from_str(&del_json)
            .map_err(|e| TestCaseError::fail(format!("parse value failed: {e}")))?;
        if let Some(obj) = del_val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<DeviceDelegation>(del_val).is_err());

        let mut set_val: serde_json::Value = serde_json::from_str(&set_json)
            .map_err(|e| TestCaseError::fail(format!("parse set value failed: {e}")))?;
        if let Some(obj) = set_val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<DeviceSet>(set_val).is_err());
    }
}
