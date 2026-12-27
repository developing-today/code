#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::device_delegations`
//! (`pkgs/id/crates/id-store/src/device_delegations.rs`).
//!
//! Run telemetry: model=Gemini (generic runtime), UTC=2026-12-26T12:45:07Z,
//! local=2026-12-26T06:45:07-06:00.

use std::collections::BTreeSet;

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use proptest::prelude::*;

fn arb_device() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("acct-main".to_owned()),
        Just("dev-laptop".to_owned()),
        Just("dev-phone".to_owned()),
        Just("dev-tablet".to_owned()),
        Just("dev-watch".to_owned()),
    ]
}

fn arb_kind() -> impl Strategy<Value = DeviceDelegationKind> {
    prop_oneof![
        Just(DeviceDelegationKind::Add),
        Just(DeviceDelegationKind::Revoke),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn prop_device_set_fold_matches_reference_oracle(
        ops in prop::collection::vec(
            (arb_kind(), any::<bool>(), any::<bool>(), arb_device()),
            0..=32,
        )
    ) {
        let account = "acct-main";
        let mut set = DeviceSet::new(account);
        let mut oracle: BTreeSet<String> = BTreeSet::new();

        for (idx, (kind, right_acct, right_signer, device)) in ops.into_iter().enumerate() {
            let acct_field = if right_acct { account } else { "acct-other" };
            let signer_field = if right_signer { acct_field } else { "foreign-key" };
            let ev_id = format!("ev-{idx}");
            let del = match kind {
                DeviceDelegationKind::Add => {
                    DeviceDelegation::add(ev_id, acct_field, device.clone(), signer_field)
                }
                DeviceDelegationKind::Revoke => {
                    DeviceDelegation::revoke(ev_id, acct_field, device.clone(), signer_field)
                }
            };

            prop_assert_eq!(del.is_account_signed(), right_signer);

            let outcome = set.apply(&del);
            if !right_acct || !right_signer {
                prop_assert_eq!(outcome, DelegationOutcome::RejectedForeignSigner);
            } else if device == account {
                prop_assert_eq!(outcome, DelegationOutcome::RejectedSelfAsDevice);
            } else {
                match kind {
                    DeviceDelegationKind::Add => {
                        if oracle.insert(device.clone()) {
                            prop_assert_eq!(outcome, DelegationOutcome::Added);
                        } else {
                            prop_assert_eq!(outcome, DelegationOutcome::AlreadyAuthorised);
                        }
                    }
                    DeviceDelegationKind::Revoke => {
                        if oracle.remove(&device) {
                            prop_assert_eq!(outcome, DelegationOutcome::Revoked);
                        } else {
                            prop_assert_eq!(outcome, DelegationOutcome::NotAuthorised);
                        }
                    }
                }
            }

            prop_assert_eq!(set.device_count(), oracle.len());
            prop_assert_eq!(&set.devices, &oracle);
            prop_assert!(!set.is_authorised(account));
            for d in ["dev-laptop", "dev-phone", "dev-tablet", "dev-watch"] {
                prop_assert_eq!(set.is_authorised(d), oracle.contains(d));
            }
        }
    }

    #[test]
    fn prop_remove_account_clears_all_devices_and_allows_readd(
        devices in prop::collection::btree_set("[a-z0-9-]{3,12}", 1..=8),
    ) {
        let account = "acct-owner";
        let mut set = DeviceSet::new(account);
        for (i, dev) in devices.iter().enumerate() {
            if dev == account {
                continue;
            }
            let del = DeviceDelegation::add(format!("a-{i}"), account, dev, account);
            prop_assert_eq!(set.apply(&del), DelegationOutcome::Added);
        }

        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
        for dev in &devices {
            prop_assert!(!set.is_authorised(dev));
        }

        if let Some(first) = devices.iter().find(|d| d.as_str() != account) {
            let readd = DeviceDelegation::add("re-0", account, first, account);
            prop_assert_eq!(set.apply(&readd), DelegationOutcome::Added);
            prop_assert_eq!(set.device_count(), 1);
            prop_assert!(set.is_authorised(first));
        }
    }

    #[test]
    fn prop_device_delegation_and_set_json_roundtrip_and_deny_unknown(
        kind in arb_kind(),
        ev in "[a-z0-9_-]{1,16}",
        acct in "[a-z0-9_-]{1,16}",
        dev in "[a-z0-9_-]{1,16}",
        signer in "[a-z0-9_-]{1,16}",
    ) {
        let del = DeviceDelegation {
            event_id: ev,
            account: acct.clone(),
            device: dev,
            kind,
            signer,
        };
        let raw = serde_json::to_string(&del).unwrap();
        let decoded: DeviceDelegation = serde_json::from_str(&raw).unwrap();
        prop_assert_eq!(decoded, del);

        let mut val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), serde_json::Value::Null);
        prop_assert!(serde_json::from_value::<DeviceDelegation>(val).is_err());

        let set = DeviceSet::new(acct);
        let set_raw = serde_json::to_string(&set).unwrap();
        let set_dec: DeviceSet = serde_json::from_str(&set_raw).unwrap();
        prop_assert_eq!(set_dec, set);
    }
}
