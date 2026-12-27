#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::device_delegations` (run 035952).
//!
//! Covers reference-model equivalence for arbitrary `device.add`/`device.revoke`
//! sequences, foreign-signer and cross-account immutability, self-as-device
//! rejection, `remove_account` clearing, and strict `serde(deny_unknown_fields)`
//! JSON roundtrips.

use std::collections::BTreeSet;

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use proptest::prelude::*;

fn key_str() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-z0-9_-]{1,20}").unwrap()
}

#[derive(Clone, Debug)]
enum Op {
    Add { device: String, signer_mode: u8 },
    Revoke { device: String, signer_mode: u8 },
    RemoveAccount,
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (key_str(), 0u8..4u8).prop_map(|(device, signer_mode)| Op::Add {
            device,
            signer_mode,
        }),
        (key_str(), 0u8..4u8).prop_map(|(device, signer_mode)| Op::Revoke {
            device,
            signer_mode,
        }),
        Just(Op::RemoveAccount),
    ]
}

proptest! {
    #[test]
    fn apply_sequence_matches_reference_model_invariants(
        account in key_str(),
        foreign_signer in key_str(),
        other_account in key_str(),
        ops in proptest::collection::vec(arb_op(), 0..64),
    ) {
        prop_assume!(foreign_signer != account && other_account != account);

        let mut set = DeviceSet::new(account.clone());
        let mut model: BTreeSet<String> = BTreeSet::new();

        for (idx, op) in ops.into_iter().enumerate() {
            let event_id = format!("ev-{idx}");
            match op {
                Op::RemoveAccount => {
                    set.remove_account();
                    model.clear();
                    prop_assert_eq!(set.account.as_str(), account.as_str());
                    prop_assert_eq!(set.device_count(), 0);
                }
                Op::Add {
                    device,
                    signer_mode,
                } => {
                    let (del_account, signer, target_device) = match signer_mode {
                        0 => (account.clone(), account.clone(), device),
                        1 => (account.clone(), foreign_signer.clone(), device),
                        2 => (other_account.clone(), other_account.clone(), device),
                        _ => (account.clone(), account.clone(), account.clone()),
                    };
                    let delegation =
                        DeviceDelegation::add(event_id, del_account, target_device.clone(), signer);
                    let outcome = set.apply(&delegation);

                    if delegation.account != account || !delegation.is_account_signed() {
                        prop_assert_eq!(outcome, DelegationOutcome::RejectedForeignSigner);
                    } else if target_device == account {
                        prop_assert_eq!(outcome, DelegationOutcome::RejectedSelfAsDevice);
                    } else if model.insert(target_device) {
                        prop_assert_eq!(outcome, DelegationOutcome::Added);
                    } else {
                        prop_assert_eq!(outcome, DelegationOutcome::AlreadyAuthorised);
                    }
                }
                Op::Revoke {
                    device,
                    signer_mode,
                } => {
                    let (del_account, signer, target_device) = match signer_mode {
                        0 => (account.clone(), account.clone(), device),
                        1 => (account.clone(), foreign_signer.clone(), device),
                        2 => (other_account.clone(), other_account.clone(), device),
                        _ => (account.clone(), account.clone(), account.clone()),
                    };
                    let delegation = DeviceDelegation::revoke(
                        event_id,
                        del_account,
                        target_device.clone(),
                        signer,
                    );
                    let outcome = set.apply(&delegation);

                    if delegation.account != account || !delegation.is_account_signed() {
                        prop_assert_eq!(outcome, DelegationOutcome::RejectedForeignSigner);
                    } else if target_device == account {
                        prop_assert_eq!(outcome, DelegationOutcome::RejectedSelfAsDevice);
                    } else if model.remove(&target_device) {
                        prop_assert_eq!(outcome, DelegationOutcome::Revoked);
                    } else {
                        prop_assert_eq!(outcome, DelegationOutcome::NotAuthorised);
                    }
                }
            }

            prop_assert_eq!(set.device_count(), model.len());
            prop_assert_eq!(&set.devices, &model);
            prop_assert!(!set.is_authorised(&account));
            for dev in &model {
                prop_assert!(set.is_authorised(dev));
            }
        }
    }

    #[test]
    fn foreign_signer_precedes_self_as_device_rejection(
        account in key_str(),
        foreign in key_str(),
        is_add in any::<bool>(),
    ) {
        prop_assume!(foreign != account);
        let mut set = DeviceSet::new(account.clone());
        let delegation = if is_add {
            DeviceDelegation::add("e-1", account.clone(), account.clone(), foreign)
        } else {
            DeviceDelegation::revoke("e-1", account.clone(), account.clone(), foreign)
        };
        prop_assert!(!delegation.is_account_signed());
        prop_assert_eq!(
            set.apply(&delegation),
            DelegationOutcome::RejectedForeignSigner
        );
        prop_assert_eq!(set.device_count(), 0);
    }

    #[test]
    fn add_and_revoke_are_idempotent_for_distinct_device(
        account in key_str(),
        device in key_str(),
    ) {
        prop_assume!(device != account);
        let mut set = DeviceSet::new(account.clone());
        let add_del = DeviceDelegation::add("e1", account.clone(), device.clone(), account.clone());
        let rev_del = DeviceDelegation::revoke("e2", account.clone(), device.clone(), account);

        prop_assert_eq!(set.apply(&add_del), DelegationOutcome::Added);
        prop_assert_eq!(set.apply(&add_del), DelegationOutcome::AlreadyAuthorised);
        prop_assert!(set.is_authorised(&device));
        prop_assert_eq!(set.device_count(), 1);

        prop_assert_eq!(set.apply(&rev_del), DelegationOutcome::Revoked);
        prop_assert_eq!(set.apply(&rev_del), DelegationOutcome::NotAuthorised);
        prop_assert!(!set.is_authorised(&device));
        prop_assert_eq!(set.device_count(), 0);
    }

    #[test]
    fn delegation_and_device_set_json_roundtrip_and_deny_unknown_fields(
        event_id in key_str(),
        account in key_str(),
        device in key_str(),
        signer in key_str(),
        is_add in any::<bool>(),
    ) {
        let delegation = if is_add {
            DeviceDelegation::add(event_id, account.clone(), device.clone(), signer)
        } else {
            DeviceDelegation::revoke(event_id, account.clone(), device.clone(), signer)
        };
        let del_json = serde_json::to_string(&delegation).unwrap();
        let del_decoded: DeviceDelegation = serde_json::from_str(&del_json).unwrap();
        prop_assert_eq!(del_decoded, delegation);

        let expected_kind = match delegation.kind {
            DeviceDelegationKind::Add => "add",
            DeviceDelegationKind::Revoke => "revoke",
        };
        let mut del_val: serde_json::Value = serde_json::from_str(&del_json).unwrap();
        prop_assert_eq!(del_val["kind"].as_str(), Some(expected_kind));
        del_val
            .as_object_mut()
            .unwrap()
            .insert("unknown_field".to_owned(), serde_json::json!(1));
        prop_assert!(serde_json::from_value::<DeviceDelegation>(del_val).is_err());

        let mut set = DeviceSet::new(account.clone());
        if device != account {
            let _ = set.apply(&DeviceDelegation::add("e-ok", account.clone(), device, account));
        }
        let set_json = serde_json::to_string(&set).unwrap();
        let set_decoded: DeviceSet = serde_json::from_str(&set_json).unwrap();
        prop_assert_eq!(set_decoded, set);

        let mut set_val: serde_json::Value = serde_json::from_str(&set_json).unwrap();
        set_val
            .as_object_mut()
            .unwrap()
            .insert("extra_field".to_owned(), serde_json::json!("bad"));
        prop_assert!(serde_json::from_value::<DeviceSet>(set_val).is_err());
    }
}
