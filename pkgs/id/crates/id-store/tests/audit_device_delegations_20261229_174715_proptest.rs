//! Property-based tests for `id_store::device_delegations` invariants.

use std::collections::BTreeSet;

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use proptest::prelude::*;

fn id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn kind_strategy() -> impl Strategy<Value = DeviceDelegationKind> {
    prop_oneof![
        Just(DeviceDelegationKind::Add),
        Just(DeviceDelegationKind::Revoke),
    ]
}

fn delegation_strategy() -> impl Strategy<Value = DeviceDelegation> {
    (
        id_strategy(),
        id_strategy(),
        id_strategy(),
        kind_strategy(),
        id_strategy(),
    )
        .prop_map(|(event_id, account, device, kind, signer)| match kind {
            DeviceDelegationKind::Add => DeviceDelegation::add(event_id, account, device, signer),
            DeviceDelegationKind::Revoke => {
                DeviceDelegation::revoke(event_id, account, device, signer)
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn device_set_fold_matches_reference_set_oracle(
        account in id_strategy(),
        events in prop::collection::vec(
            (
                id_strategy(),
                prop::bool::ANY,
                prop::bool::ANY,
                prop::bool::ANY,
                id_strategy(),
                kind_strategy(),
            ),
            1..32,
        ),
    ) {
        let mut set = DeviceSet::new(account.clone());
        let mut oracle = BTreeSet::new();

        for (event_id, same_account, account_signed, self_device, candidate_dev, kind) in events {
            let del_account = if same_account {
                account.clone()
            } else {
                format!("{account}-other")
            };
            let signer = if account_signed {
                del_account.clone()
            } else {
                format!("{del_account}-foreign")
            };
            let device = if self_device {
                account.clone()
            } else {
                candidate_dev
            };
            let delegation = match kind {
                DeviceDelegationKind::Add => {
                    DeviceDelegation::add(event_id, del_account, device.clone(), signer)
                }
                DeviceDelegationKind::Revoke => {
                    DeviceDelegation::revoke(event_id, del_account, device.clone(), signer)
                }
            };

            let expected = if delegation.account != account || !delegation.is_account_signed() {
                DelegationOutcome::RejectedForeignSigner
            } else if delegation.device == account {
                DelegationOutcome::RejectedSelfAsDevice
            } else {
                match kind {
                    DeviceDelegationKind::Add => {
                        if oracle.insert(device.clone()) {
                            DelegationOutcome::Added
                        } else {
                            DelegationOutcome::AlreadyAuthorised
                        }
                    }
                    DeviceDelegationKind::Revoke => {
                        if oracle.remove(&device) {
                            DelegationOutcome::Revoked
                        } else {
                            DelegationOutcome::NotAuthorised
                        }
                    }
                }
            };

            let actual = set.apply(&delegation);
            prop_assert_eq!(actual, expected);
            prop_assert_eq!(set.device_count(), oracle.len());
            prop_assert_eq!(set.is_authorised(&device), oracle.contains(&device));
            prop_assert!(!set.is_authorised(&account));
        }

        prop_assert_eq!(&set.devices, &oracle);
    }

    #[test]
    fn foreign_signer_and_wrong_account_delegations_never_mutate_set(
        account in id_strategy(),
        initial_devices in prop::collection::btree_set(id_strategy(), 0..8),
        target_device in id_strategy(),
        kind in kind_strategy(),
        wrong_account in any::<bool>(),
    ) {
        let mut set = DeviceSet::new(account.clone());
        for (i, dev) in initial_devices.iter().enumerate() {
            if dev != &account {
                let _ = set.apply(&DeviceDelegation::add(
                    format!("seed-{i}"),
                    account.clone(),
                    dev.clone(),
                    account.clone(),
                ));
            }
        }
        let snapshot = set.clone();

        let (del_account, signer) = if wrong_account {
            let other = format!("{account}-other");
            (other.clone(), other)
        } else {
            (account.clone(), format!("{account}-foreign"))
        };
        let delegation = match kind {
            DeviceDelegationKind::Add => {
                DeviceDelegation::add("e-foreign", del_account, target_device, signer)
            }
            DeviceDelegationKind::Revoke => {
                DeviceDelegation::revoke("e-foreign", del_account, target_device, signer)
            }
        };

        prop_assert_eq!(
            set.apply(&delegation),
            DelegationOutcome::RejectedForeignSigner
        );
        prop_assert_eq!(set, snapshot);
    }

    #[test]
    fn self_as_device_is_always_rejected_for_add_and_revoke(
        account in id_strategy(),
        event_id in id_strategy(),
        kind in kind_strategy(),
    ) {
        let mut set = DeviceSet::new(account.clone());
        let delegation = match kind {
            DeviceDelegationKind::Add => {
                DeviceDelegation::add(event_id, account.clone(), account.clone(), account.clone())
            }
            DeviceDelegationKind::Revoke => DeviceDelegation::revoke(
                event_id,
                account.clone(),
                account.clone(),
                account.clone(),
            ),
        };
        prop_assert!(delegation.is_account_signed());
        prop_assert_eq!(
            set.apply(&delegation),
            DelegationOutcome::RejectedSelfAsDevice
        );
        prop_assert!(!set.is_authorised(&account));
        prop_assert_eq!(set.device_count(), 0);
    }

    #[test]
    fn remove_account_revokes_all_authorised_devices(
        account in id_strategy(),
        devices in prop::collection::btree_set(id_strategy(), 0..12),
    ) {
        let mut set = DeviceSet::new(account.clone());
        let mut added = Vec::new();
        for (i, dev) in devices.into_iter().enumerate() {
            if dev != account {
                let res = set.apply(&DeviceDelegation::add(
                    format!("add-{i}"),
                    account.clone(),
                    dev.clone(),
                    account.clone(),
                ));
                prop_assert_eq!(res, DelegationOutcome::Added);
                added.push(dev);
            }
        }
        prop_assert_eq!(set.device_count(), added.len());

        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
        for dev in &added {
            prop_assert!(!set.is_authorised(dev));
        }
    }

    #[test]
    fn serde_json_round_trip_preserves_delegation_and_device_set(
        delegation in delegation_strategy(),
        account in id_strategy(),
        devices in prop::collection::btree_set(id_strategy(), 0..8),
    ) {
        let del_json = serde_json::to_string(&delegation)
            .map_err(|err| TestCaseError::fail(format!("serialize delegation failed: {err}")))?;
        let expected_kind_token = match delegation.kind {
            DeviceDelegationKind::Add => ""kind":"add"",
            DeviceDelegationKind::Revoke => ""kind":"revoke"",
        };
        prop_assert!(del_json.contains(expected_kind_token));
        let decoded_del: DeviceDelegation = serde_json::from_str(&del_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize delegation failed: {err}")))?;
        prop_assert_eq!(decoded_del, delegation);

        let mut set = DeviceSet::new(account.clone());
        for (i, dev) in devices.into_iter().enumerate() {
            if dev != account {
                let _ = set.apply(&DeviceDelegation::add(
                    format!("e-{i}"),
                    account.clone(),
                    dev,
                    account.clone(),
                ));
            }
        }
        let set_json = serde_json::to_string(&set)
            .map_err(|err| TestCaseError::fail(format!("serialize set failed: {err}")))?;
        let decoded_set: DeviceSet = serde_json::from_str(&set_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize set failed: {err}")))?;
        prop_assert_eq!(&decoded_set, &set);
        prop_assert_eq!(decoded_set.device_count(), set.device_count());
    }

    #[test]
    fn serde_deny_unknown_fields_and_invalid_kind_rejected(
        delegation in delegation_strategy(),
        account in id_strategy(),
        extra_key in "[a-z][a-z0-9_]{1,16}",
    ) {
        let del_known = ["event_id", "account", "device", "kind", "signer"];
        if !del_known.contains(&extra_key.as_str()) {
            let mut val = serde_json::to_value(&delegation)
                .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
            let Some(obj) = val.as_object_mut() else {
                return Err(TestCaseError::fail("expected JSON object"));
            };
            obj.insert(extra_key.clone(), serde_json::Value::Bool(true));
            prop_assert!(serde_json::from_value::<DeviceDelegation>(val).is_err());
        }

        let set_known = ["account", "devices"];
        if !set_known.contains(&extra_key.as_str()) {
            let set = DeviceSet::new(account);
            let mut val = serde_json::to_value(&set)
                .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
            let Some(obj) = val.as_object_mut() else {
                return Err(TestCaseError::fail("expected JSON object"));
            };
            obj.insert(extra_key.clone(), serde_json::Value::Bool(true));
            prop_assert!(serde_json::from_value::<DeviceSet>(val).is_err());
        }

        if extra_key != "add" && extra_key != "revoke" {
            let val = serde_json::Value::String(extra_key);
            prop_assert!(serde_json::from_value::<DeviceDelegationKind>(val).is_err());
        }
    }
}
