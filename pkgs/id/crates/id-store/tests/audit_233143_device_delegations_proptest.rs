//! Property-based audit suite for `id_store::device_delegations` (run 233143).
//!
//! Audited module: `pkgs/id/crates/id-store/src/device_delegations.rs`
//! Refs #22201, #4405, #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use proptest::prelude::*;

fn key_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("acct-alpha".to_owned()),
        Just("acct-beta".to_owned()),
        Just("dev-laptop".to_owned()),
        Just("dev-phone".to_owned()),
        Just("dev-tablet".to_owned()),
        Just("foreign-key".to_owned()),
        "[a-z0-9_-]{1,12}",
    ]
}

fn op_strategy() -> impl Strategy<Value = (String, String, String, bool)> {
    (
        key_strategy(),
        key_strategy(),
        key_strategy(),
        any::<bool>(),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Arbitrary sequences of account-signed, foreign-signed, cross-account, and
    /// self-as-device delegations match an independent BTreeSet reference model.
    #[test]
    fn fold_matches_reference_model(
        account in "[a-z0-9_-]{1,10}",
        ops in prop::collection::vec(op_strategy(), 0..48),
    ) {
        let mut set = DeviceSet::new(account.clone());
        let mut expected: BTreeSet<String> = BTreeSet::new();

        for (idx, (op_account, device, signer, is_add)) in ops.into_iter().enumerate() {
            let event_id = format!("evt-{idx}");
            let delegation = if is_add {
                DeviceDelegation::add(event_id, op_account.clone(), device.clone(), signer.clone())
            } else {
                DeviceDelegation::revoke(event_id, op_account.clone(), device.clone(), signer.clone())
            };

            let outcome = set.apply(&delegation);
            let expected_outcome = if op_account != account || signer != account {
                DelegationOutcome::RejectedForeignSigner
            } else if device == account {
                DelegationOutcome::RejectedSelfAsDevice
            } else if is_add {
                if expected.insert(device.clone()) {
                    DelegationOutcome::Added
                } else {
                    DelegationOutcome::AlreadyAuthorised
                }
            } else if expected.remove(&device) {
                DelegationOutcome::Revoked
            } else {
                DelegationOutcome::NotAuthorised
            };

            prop_assert_eq!(outcome, expected_outcome);
            prop_assert_eq!(set.device_count(), expected.len());
            prop_assert_eq!(set.is_authorised(&device), expected.contains(&device));
            prop_assert!(!set.is_authorised(&account));
        }

        prop_assert_eq!(&set.devices, &expected);
    }

    /// Foreign-signed and cross-account delegations never mutate the device set,
    /// whether the target device is currently authorised or not.
    #[test]
    fn foreign_and_cross_account_delegations_are_inert(
        account in "acct-[a-z]{1,6}",
        other_account in "other-[a-z]{1,6}",
        device in "dev-[a-z]{1,6}",
        foreign_signer in "rogue-[a-z]{1,6}",
        pre_add in any::<bool>(),
        is_add in any::<bool>(),
    ) {
        let mut set = DeviceSet::new(account.clone());
        if pre_add {
            let seed = DeviceDelegation::add("seed", account.clone(), device.clone(), account.clone());
            prop_assert_eq!(set.apply(&seed), DelegationOutcome::Added);
        }
        let snapshot = set.clone();

        let bad_signer = if is_add {
            DeviceDelegation::add("e1", account.clone(), device.clone(), foreign_signer)
        } else {
            DeviceDelegation::revoke("e1", account.clone(), device.clone(), foreign_signer)
        };
        prop_assert!(!bad_signer.is_account_signed());
        prop_assert_eq!(set.apply(&bad_signer), DelegationOutcome::RejectedForeignSigner);
        prop_assert_eq!(&set, &snapshot);

        let wrong_account = if is_add {
            DeviceDelegation::add("e2", other_account.clone(), device, other_account)
        } else {
            DeviceDelegation::revoke("e2", other_account.clone(), device, other_account)
        };
        prop_assert!(wrong_account.is_account_signed());
        prop_assert_eq!(set.apply(&wrong_account), DelegationOutcome::RejectedForeignSigner);
        prop_assert_eq!(&set, &snapshot);
    }

    /// Self-as-device is rejected for both Add and Revoke when account-signed, and
    /// RejectedForeignSigner takes precedence when foreign-signed.
    #[test]
    fn self_as_device_rejection_and_precedence(
        account in "acct-[a-z0-9]{1,8}",
        foreign in "foreign-[a-z0-9]{1,8}",
        is_add in any::<bool>(),
    ) {
        let mut set = DeviceSet::new(account.clone());
        let self_del = if is_add {
            DeviceDelegation::add("e1", account.clone(), account.clone(), account.clone())
        } else {
            DeviceDelegation::revoke("e1", account.clone(), account.clone(), account.clone())
        };
        prop_assert_eq!(set.apply(&self_del), DelegationOutcome::RejectedSelfAsDevice);
        prop_assert_eq!(set.device_count(), 0);

        let foreign_self = if is_add {
            DeviceDelegation::add("e2", account.clone(), account.clone(), foreign)
        } else {
            DeviceDelegation::revoke("e2", account.clone(), account.clone(), foreign)
        };
        prop_assert_eq!(set.apply(&foreign_self), DelegationOutcome::RejectedForeignSigner);
        prop_assert_eq!(set.device_count(), 0);
    }

    /// Removing an account clears every device, and serde round-trips preserve
    /// exact equality, authorisation checks, and unknown-field rejection.
    #[test]
    fn remove_account_and_serde_round_trip(
        account in "acct-[a-z0-9]{1,8}",
        devices in prop::collection::vec("dev-[a-z0-9]{1,8}", 0..16),
    ) {
        let mut set = DeviceSet::new(account.clone());
        for (i, dev) in devices.iter().enumerate() {
            let del = DeviceDelegation::add(format!("e-{i}"), account.clone(), dev.clone(), account.clone());
            let del_json = serde_json::to_string(&del).expect("serialize delegation");
            let del_back: DeviceDelegation = serde_json::from_str(&del_json).expect("deserialize delegation");
            prop_assert_eq!(&del_back, &del);
            prop_assert_eq!(del_back.kind, DeviceDelegationKind::Add);
            let _ = set.apply(&del_back);
        }

        let set_json = serde_json::to_string(&set).expect("serialize set");
        let set_back: DeviceSet = serde_json::from_str(&set_json).expect("deserialize set");
        prop_assert_eq!(&set_back, &set);
        for dev in &devices {
            prop_assert!(set_back.is_authorised(dev));
        }

        let mut val = serde_json::to_value(&set).expect("to_value");
        val.as_object_mut()
            .expect("json object")
            .insert("unexpected_field".to_owned(), serde_json::json!(1));
        prop_assert!(serde_json::from_value::<DeviceSet>(val).is_err());

        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
        for dev in &devices {
            prop_assert!(!set.is_authorised(dev));
        }
    }
}
