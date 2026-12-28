//! Property-based tests for `id_store::device_delegations` (audit run 213036).

use std::collections::{BTreeMap, BTreeSet};

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use proptest::prelude::*;

fn id_strategy() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-z0-9_-]{1,16}")
        .unwrap_or_else(|_| Just("id0".to_owned()).boxed())
}

#[derive(Clone, Debug)]
enum Op {
    Add {
        event_id: String,
        account: String,
        device: String,
    },
    Revoke {
        event_id: String,
        account: String,
        device: String,
    },
    RemoveAccount {
        account: String,
    },
}

fn op_strategy() -> impl Strategy<Value = Op> {
    let account_pool = prop_oneof![
        Just("acct-a".to_owned()),
        Just("acct-b".to_owned()),
        Just("acct-c".to_owned()),
    ];
    let device_pool = prop_oneof![
        Just("dev-1".to_owned()),
        Just("dev-2".to_owned()),
        Just("dev-3".to_owned()),
        Just("dev-4".to_owned()),
    ];
    prop_oneof![
        (id_strategy(), account_pool.clone(), device_pool.clone()).prop_map(
            |(event_id, account, device)| Op::Add {
                event_id,
                account,
                device,
            }
        ),
        (id_strategy(), account_pool.clone(), device_pool).prop_map(
            |(event_id, account, device)| Op::Revoke {
                event_id,
                account,
                device,
            }
        ),
        account_pool.prop_map(|account| Op::RemoveAccount { account }),
    ]
}

proptest! {
    #[test]
    fn prop_device_delegation_json_roundtrip_and_deny_unknown_fields(
        is_add in any::<bool>(),
        event_id in id_strategy(),
        account in id_strategy(),
        device in id_strategy(),
        ts in any::<u64>(),
    ) {
        let ev = if is_add {
            DeviceDelegation::add(event_id, account, device, ts)
        } else {
            DeviceDelegation::revoke(event_id, account, device, ts)
        };
        prop_assert!(ev.is_account_signed());
        prop_assert_eq!(
            ev.kind,
            if is_add {
                DeviceDelegationKind::Add
            } else {
                DeviceDelegationKind::Revoke
            }
        );

        let Ok(json) = serde_json::to_string(&ev) else {
            return Err(TestCaseError::fail("DeviceDelegation failed to serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<DeviceDelegation>(&json) else {
            return Err(TestCaseError::fail("DeviceDelegation failed to deserialize"));
        };
        prop_assert_eq!(decoded, ev);

        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) else {
            return Err(TestCaseError::fail("failed to parse JSON value"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        let with_extra = val.to_string();
        prop_assert!(serde_json::from_str::<DeviceDelegation>(&with_extra).is_err());
    }

    #[test]
    fn prop_foreign_signer_and_self_delegation_never_mutate_set(
        is_add in any::<bool>(),
        event_id in id_strategy(),
        account in id_strategy(),
        device in id_strategy(),
        foreign_signer in id_strategy(),
        ts in any::<u64>(),
    ) {
        let mut set = DeviceSet::new();
        let seed_device = format!("{account}-seed");
        let seed_ev = DeviceDelegation::add("seed-ev", account.clone(), seed_device.clone(), 1);
        prop_assert_eq!(set.apply(&seed_ev), DelegationOutcome::Added);
        let before = set.clone();

        if foreign_signer != account {
            let mut ev = if is_add {
                DeviceDelegation::add(event_id.clone(), account.clone(), device.clone(), ts)
            } else {
                DeviceDelegation::revoke(event_id.clone(), account.clone(), device.clone(), ts)
            };
            ev.signed_by = foreign_signer;
            prop_assert!(!ev.is_account_signed());
            prop_assert_eq!(set.apply(&ev), DelegationOutcome::RejectedForeignSigner);
            prop_assert_eq!(&set, &before);
        }

        let self_ev = if is_add {
            DeviceDelegation::add(event_id, account.clone(), account.clone(), ts)
        } else {
            DeviceDelegation::revoke(event_id, account.clone(), account.clone(), ts)
        };
        prop_assert!(self_ev.is_account_signed());
        prop_assert_eq!(set.apply(&self_ev), DelegationOutcome::RejectedSelfAsDevice);
        prop_assert!(!set.is_authorised(&account, &account));
        prop_assert_eq!(&set, &before);
    }

    #[test]
    fn prop_apply_add_revoke_idempotence_and_device_count_accounting(
        ops in prop::collection::vec(op_strategy(), 1..64),
    ) {
        let mut set = DeviceSet::new();
        let mut model: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        for (step, op) in ops.into_iter().enumerate() {
            let ts = u64::try_from(step).unwrap_or(u64::MAX);
            match op {
                Op::Add { event_id, account, device } => {
                    let ev = DeviceDelegation::add(event_id, account.clone(), device.clone(), ts);
                    let outcome = set.apply(&ev);
                    let inserted = model.entry(account.clone()).or_default().insert(device.clone());
                    let expected = if inserted {
                        DelegationOutcome::Added
                    } else {
                        DelegationOutcome::AlreadyAuthorised
                    };
                    prop_assert_eq!(outcome, expected);
                    prop_assert!(set.is_authorised(&account, &device));
                }
                Op::Revoke { event_id, account, device } => {
                    let ev = DeviceDelegation::revoke(event_id, account.clone(), device.clone(), ts);
                    let outcome = set.apply(&ev);
                    let removed = model
                        .get_mut(&account)
                        .is_some_and(|devs| devs.remove(&device));
                    if model.get(&account).is_some_and(BTreeSet::is_empty) {
                        model.remove(&account);
                    }
                    let expected = if removed {
                        DelegationOutcome::Revoked
                    } else {
                        DelegationOutcome::NotAuthorised
                    };
                    prop_assert_eq!(outcome, expected);
                    prop_assert!(!set.is_authorised(&account, &device));
                }
                Op::RemoveAccount { account } => {
                    set.remove_account(&account);
                    model.remove(&account);
                    prop_assert_eq!(set.device_count(&account), 0);
                }
            }

            for acct in ["acct-a", "acct-b", "acct-c"] {
                let expected_count = model.get(acct).map_or(0, BTreeSet::len);
                prop_assert_eq!(set.device_count(acct), expected_count);
                for dev in ["dev-1", "dev-2", "dev-3", "dev-4"] {
                    let expected_auth = model.get(acct).is_some_and(|devs| devs.contains(dev));
                    prop_assert_eq!(set.is_authorised(acct, dev), expected_auth);
                }
            }
        }
    }

    #[test]
    fn prop_device_set_json_roundtrip_and_deny_unknown_fields(
        ops in prop::collection::vec(op_strategy(), 0..32),
    ) {
        let mut set = DeviceSet::new();
        for (step, op) in ops.into_iter().enumerate() {
            let ts = u64::try_from(step).unwrap_or(u64::MAX);
            match op {
                Op::Add { event_id, account, device } => {
                    let _ = set.apply(&DeviceDelegation::add(event_id, account, device, ts));
                }
                Op::Revoke { event_id, account, device } => {
                    let _ = set.apply(&DeviceDelegation::revoke(event_id, account, device, ts));
                }
                Op::RemoveAccount { account } => set.remove_account(&account),
            }
        }

        let Ok(json) = serde_json::to_string(&set) else {
            return Err(TestCaseError::fail("DeviceSet failed to serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<DeviceSet>(&json) else {
            return Err(TestCaseError::fail("DeviceSet failed to deserialize"));
        };
        prop_assert_eq!(decoded, set);

        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) else {
            return Err(TestCaseError::fail("failed to parse DeviceSet JSON value"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unknown_field".to_owned(), serde_json::Value::Null);
        }
        prop_assert!(serde_json::from_str::<DeviceSet>(&val.to_string()).is_err());
    }
}
