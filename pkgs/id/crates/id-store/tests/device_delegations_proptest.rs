//! Property-based tests for `id_store::device_delegations`.
//!
//! Validates reference-model equivalence for arbitrary `device.add` /
//! `device.revoke` delegation sequences, strict foreign-signer and
//! cross-account inertness, self-as-device rejection, distinct-device
//! counting, account removal clearing, and serde JSON round-trips.
//!
//! Refs #22201, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("acct-a".to_owned()),
        Just("acct-b".to_owned()),
        Just("dev-1".to_owned()),
        Just("dev-2".to_owned()),
        Just("dev-3".to_owned()),
        Just("foreign".to_owned()),
    ]
}

fn arb_delegation() -> impl Strategy<Value = DeviceDelegation> {
    (
        "[a-z0-9]{1,8}",
        arb_id(),
        arb_id(),
        prop_oneof![
            Just(DeviceDelegationKind::Add),
            Just(DeviceDelegationKind::Revoke)
        ],
        arb_id(),
    )
        .prop_map(
            |(event_id, account, device, kind, signer)| DeviceDelegation {
                event_id,
                account,
                device,
                kind,
                signer,
            },
        )
}

proptest! {
    #[test]
    fn device_set_matches_reference_model_over_arbitrary_sequences(
        account in arb_id(),
        ops in prop::collection::vec(arb_delegation(), 0..=40),
    ) {
        let mut set = DeviceSet::new(account.clone());
        let mut expected: BTreeSet<String> = BTreeSet::new();

        for d in &ops {
            let outcome = set.apply(d);
            let want_outcome = if d.account != account || d.signer != d.account {
                DelegationOutcome::RejectedForeignSigner
            } else if d.device == account {
                DelegationOutcome::RejectedSelfAsDevice
            } else {
                match d.kind {
                    DeviceDelegationKind::Add => {
                        if expected.insert(d.device.clone()) {
                            DelegationOutcome::Added
                        } else {
                            DelegationOutcome::AlreadyAuthorised
                        }
                    }
                    DeviceDelegationKind::Revoke => {
                        if expected.remove(&d.device) {
                            DelegationOutcome::Revoked
                        } else {
                            DelegationOutcome::NotAuthorised
                        }
                    }
                }
            };

            prop_assert_eq!(outcome, want_outcome);
            prop_assert_eq!(set.device_count(), expected.len());
            prop_assert!(!set.is_authorised(&account));
            for dev in &expected {
                prop_assert!(set.is_authorised(dev));
            }
        }

        // JSON round-trip preserves exact state and authorisation decisions.
        let json = serde_json::to_string(&set).unwrap();
        let decoded: DeviceSet = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &set);
        prop_assert_eq!(decoded.device_count(), expected.len());

        // Account removal clears every authorised device.
        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
        for dev in &expected {
            prop_assert!(!set.is_authorised(dev));
        }
    }

    #[test]
    fn device_delegation_serde_roundtrip_and_is_account_signed(
        delegation in arb_delegation(),
    ) {
        prop_assert_eq!(
            delegation.is_account_signed(),
            delegation.signer == delegation.account
        );
        let json = serde_json::to_string(&delegation).unwrap();
        let back: DeviceDelegation = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(back, delegation);
    }
}
