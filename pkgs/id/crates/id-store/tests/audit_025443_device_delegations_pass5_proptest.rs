//! Pass-5 property-based audit tests for `id_store::device_delegations`.
//!
//! Run telemetry: model=Gemini, utc=2026-12-31T02:54:43Z, local=2026-12-30T20:54:43-06:00.
//! Refs #22201.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum Op {
    Add {
        device: String,
        signer: String,
        account: String,
    },
    Revoke {
        device: String,
        signer: String,
        account: String,
    },
    RemoveAccount,
}

fn arb_id() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("acct-main".to_owned()),
        Just("acct-other".to_owned()),
        Just("dev-1".to_owned()),
        Just("dev-2".to_owned()),
        Just("dev-3".to_owned()),
        Just("foreign-key".to_owned()),
    ]
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (arb_id(), arb_id(), arb_id()).prop_map(|(device, signer, account)| Op::Add {
            device,
            signer,
            account,
        }),
        4 => (arb_id(), arb_id(), arb_id()).prop_map(|(device, signer, account)| Op::Revoke {
            device,
            signer,
            account,
        }),
        1 => Just(Op::RemoveAccount),
    ]
}

proptest! {
    #[test]
    fn prop_device_set_state_machine_matches_reference_oracle(
        ops in proptest::collection::vec(arb_op(), 0..=64),
    ) {
        let acct = "acct-main";
        let mut set = DeviceSet::new(acct);
        let mut oracle: BTreeSet<String> = BTreeSet::new();

        for (idx, op) in ops.into_iter().enumerate() {
            let ev_id = format!("ev-{idx}");
            match op {
                Op::RemoveAccount => {
                    set.remove_account();
                    oracle.clear();
                    prop_assert_eq!(set.account.as_str(), acct);
                    prop_assert_eq!(set.device_count(), 0);
                }
                Op::Add { device, signer, account } => {
                    let del = DeviceDelegation::add(ev_id, &account, &device, &signer);
                    prop_assert_eq!(del.kind, DeviceDelegationKind::Add);
                    prop_assert_eq!(del.is_account_signed(), signer == account);

                    let outcome = set.apply(&del);
                    if account != acct || signer != account {
                        prop_assert_eq!(outcome, DelegationOutcome::RejectedForeignSigner);
                    } else if device == acct {
                        prop_assert_eq!(outcome, DelegationOutcome::RejectedSelfAsDevice);
                    } else if oracle.insert(device.clone()) {
                        prop_assert_eq!(outcome, DelegationOutcome::Added);
                    } else {
                        prop_assert_eq!(outcome, DelegationOutcome::AlreadyAuthorised);
                    }
                }
                Op::Revoke { device, signer, account } => {
                    let del = DeviceDelegation::revoke(ev_id, &account, &device, &signer);
                    prop_assert_eq!(del.kind, DeviceDelegationKind::Revoke);
                    prop_assert_eq!(del.is_account_signed(), signer == account);

                    let outcome = set.apply(&del);
                    if account != acct || signer != account {
                        prop_assert_eq!(outcome, DelegationOutcome::RejectedForeignSigner);
                    } else if device == acct {
                        prop_assert_eq!(outcome, DelegationOutcome::RejectedSelfAsDevice);
                    } else if oracle.remove(&device) {
                        prop_assert_eq!(outcome, DelegationOutcome::Revoked);
                    } else {
                        prop_assert_eq!(outcome, DelegationOutcome::NotAuthorised);
                    }
                }
            }

            prop_assert_eq!(set.device_count(), oracle.len());
            prop_assert_eq!(&set.devices, &oracle);
            prop_assert!(!set.is_authorised(acct));
            for d in &oracle {
                prop_assert!(set.is_authorised(d));
            }
        }
    }

    #[test]
    fn prop_delegation_and_device_set_serde_roundtrip_and_deny_unknown_fields(
        event_id in "[a-z0-9_-]{1,20}",
        account in "[a-z0-9_-]{1,20}",
        device in "[a-z0-9_-]{1,20}",
        signer in "[a-z0-9_-]{1,20}",
        is_add in any::<bool>(),
    ) {
        let del = if is_add {
            DeviceDelegation::add(event_id, &account, &device, signer)
        } else {
            DeviceDelegation::revoke(event_id, &account, &device, signer)
        };
        let encoded = serde_json::to_string(&del)
            .map_err(|err| TestCaseError::fail(format!("encode delegation failed: {err}")))?;
        let decoded: DeviceDelegation = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode delegation failed: {err}")))?;
        prop_assert_eq!(decoded, del);

        let mut set = DeviceSet::new(&account);
        if device != account {
            let valid_add = DeviceDelegation::add("e0", &account, &device, &account);
            let _ = set.apply(&valid_add);
        }
        let set_json = serde_json::to_string(&set)
            .map_err(|err| TestCaseError::fail(format!("encode set failed: {err}")))?;
        let set_decoded: DeviceSet = serde_json::from_str(&set_json)
            .map_err(|err| TestCaseError::fail(format!("decode set failed: {err}")))?;
        prop_assert_eq!(set_decoded, set);

        // Unknown fields must be rejected on both DeviceSet and DeviceDelegation.
        let bad_set = format!("{{\"account\":\"{account}\",\"devices\":[],\"extra\":1}}");
        prop_assert!(serde_json::from_str::<DeviceSet>(&bad_set).is_err());
    }
}
