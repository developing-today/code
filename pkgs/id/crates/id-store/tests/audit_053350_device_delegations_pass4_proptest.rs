//! Pass-4 property-based audit tests for `id_store::device_delegations` (Refs #22201).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum Op {
    Add {
        event_id: String,
        account_idx: u8,
        device_idx: u8,
        signer_idx: u8,
    },
    Revoke {
        event_id: String,
        account_idx: u8,
        device_idx: u8,
        signer_idx: u8,
    },
    RemoveAccount,
}

fn key_name(idx: u8) -> String {
    match idx % 6 {
        0 => "acct-primary".to_owned(),
        1 => "acct-foreign".to_owned(),
        2 => "dev-laptop".to_owned(),
        3 => "dev-phone".to_owned(),
        4 => "dev-tablet".to_owned(),
        _ => "dev-desktop".to_owned(),
    }
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0u16..500u16, 0u8..6u8, 0u8..6u8, 0u8..6u8).prop_map(|(id, a, d, s)| Op::Add {
            event_id: format!("ev-add-{id}"),
            account_idx: a,
            device_idx: d,
            signer_idx: s,
        }),
        (0u16..500u16, 0u8..6u8, 0u8..6u8, 0u8..6u8).prop_map(|(id, a, d, s)| Op::Revoke {
            event_id: format!("ev-rev-{id}"),
            account_idx: a,
            device_idx: d,
            signer_idx: s,
        }),
        Just(Op::RemoveAccount),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// State-machine oracle: `DeviceSet::apply` and `remove_account` match a reference
    /// `BTreeSet<String>` model over arbitrary sequences of valid, foreign-signed,
    /// wrong-account, and self-as-device delegations.
    #[test]
    fn device_set_matches_reference_model(ops in prop::collection::vec(op_strategy(), 1..40)) {
        let account = key_name(0);
        let mut set = DeviceSet::new(account.clone());
        let mut model: BTreeSet<String> = BTreeSet::new();

        for op in ops {
            match op {
                Op::RemoveAccount => {
                    set.remove_account();
                    model.clear();
                    prop_assert_eq!(set.device_count(), 0);
                }
                Op::Add { event_id, account_idx, device_idx, signer_idx } => {
                    let acct = key_name(account_idx);
                    let dev = key_name(device_idx);
                    let signer = key_name(signer_idx);
                    let del = DeviceDelegation::add(event_id, acct.clone(), dev.clone(), signer.clone());
                    prop_assert_eq!(del.is_account_signed(), signer == acct);
                    prop_assert_eq!(del.kind, DeviceDelegationKind::Add);

                    let outcome = set.apply(&del);
                    let expected = if acct != account || signer != acct {
                        DelegationOutcome::RejectedForeignSigner
                    } else if dev == account {
                        DelegationOutcome::RejectedSelfAsDevice
                    } else if model.insert(dev.clone()) {
                        DelegationOutcome::Added
                    } else {
                        DelegationOutcome::AlreadyAuthorised
                    };
                    prop_assert_eq!(outcome, expected);
                }
                Op::Revoke { event_id, account_idx, device_idx, signer_idx } => {
                    let acct = key_name(account_idx);
                    let dev = key_name(device_idx);
                    let signer = key_name(signer_idx);
                    let del = DeviceDelegation::revoke(event_id, acct.clone(), dev.clone(), signer.clone());
                    prop_assert_eq!(del.is_account_signed(), signer == acct);
                    prop_assert_eq!(del.kind, DeviceDelegationKind::Revoke);

                    let outcome = set.apply(&del);
                    let expected = if acct != account || signer != acct {
                        DelegationOutcome::RejectedForeignSigner
                    } else if dev == account {
                        DelegationOutcome::RejectedSelfAsDevice
                    } else if model.remove(&dev) {
                        DelegationOutcome::Revoked
                    } else {
                        DelegationOutcome::NotAuthorised
                    };
                    prop_assert_eq!(outcome, expected);
                }
            }

            prop_assert_eq!(set.device_count(), model.len());
            for idx in 0u8..6u8 {
                let candidate = key_name(idx);
                prop_assert_eq!(set.is_authorised(&candidate), model.contains(&candidate));
            }
            prop_assert!(!set.is_authorised(&account));
        }
    }

    /// Repeated adds and revokes are idempotent and never inflate `device_count()`.
    #[test]
    fn add_and_revoke_idempotence(
        devices in prop::collection::vec("[a-z0-9-]{3,16}", 1..12),
    ) {
        let account = "acct-root".to_owned();
        let mut set = DeviceSet::new(account.clone());
        let mut unique = BTreeSet::new();

        for (i, dev) in devices.iter().enumerate() {
            prop_assume!(dev != &account);
            let first = set.apply(&DeviceDelegation::add(
                format!("e1-{i}"),
                account.clone(),
                dev.clone(),
                account.clone(),
            ));
            let second = set.apply(&DeviceDelegation::add(
                format!("e2-{i}"),
                account.clone(),
                dev.clone(),
                account.clone(),
            ));
            if unique.insert(dev.clone()) {
                prop_assert_eq!(first, DelegationOutcome::Added);
            } else {
                prop_assert_eq!(first, DelegationOutcome::AlreadyAuthorised);
            }
            prop_assert_eq!(second, DelegationOutcome::AlreadyAuthorised);
            prop_assert_eq!(set.device_count(), unique.len());
        }

        for (i, dev) in unique.iter().enumerate() {
            let r1 = set.apply(&DeviceDelegation::revoke(
                format!("r1-{i}"),
                account.clone(),
                dev.clone(),
                account.clone(),
            ));
            let r2 = set.apply(&DeviceDelegation::revoke(
                format!("r2-{i}"),
                account.clone(),
                dev.clone(),
                account.clone(),
            ));
            prop_assert_eq!(r1, DelegationOutcome::Revoked);
            prop_assert_eq!(r2, DelegationOutcome::NotAuthorised);
            prop_assert!(!set.is_authorised(dev));
        }
        prop_assert_eq!(set.device_count(), 0);
    }

    /// JSON roundtrip and `deny_unknown_fields` enforcement for `DeviceDelegation` and `DeviceSet`.
    #[test]
    fn serde_roundtrip_and_unknown_field_rejection(
        event_id in "[a-zA-Z0-9_-]{1,16}",
        account in "[a-zA-Z0-9_-]{1,16}",
        device in "[a-zA-Z0-9_-]{1,16}",
        signer in "[a-zA-Z0-9_-]{1,16}",
        is_add in any::<bool>(),
    ) {
        let del = if is_add {
            DeviceDelegation::add(event_id, account.clone(), device.clone(), signer)
        } else {
            DeviceDelegation::revoke(event_id, account.clone(), device.clone(), signer)
        };
        let encoded = serde_json::to_string(&del).unwrap();
        let decoded: DeviceDelegation = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(&decoded, &del);

        let mut val: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        prop_assert!(serde_json::from_value::<DeviceDelegation>(val).is_err());

        let mut set = DeviceSet::new(account.clone());
        if device != account {
            let _ = set.apply(&DeviceDelegation::add("ev-0", account.clone(), device, account));
        }
        let set_json = serde_json::to_string(&set).unwrap();
        let set_dec: DeviceSet = serde_json::from_str(&set_json).unwrap();
        prop_assert_eq!(&set_dec, &set);

        let mut set_val: serde_json::Value = serde_json::from_str(&set_json).unwrap();
        set_val
            .as_object_mut()
            .unwrap()
            .insert("unknown_field".to_owned(), serde_json::json!(1));
        prop_assert!(serde_json::from_value::<DeviceSet>(set_val).is_err());
    }
}
