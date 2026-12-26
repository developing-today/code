//! Cross-module property-based tests for `id_store::device_delegations` and
//! `id_store::setup_custody` (Refs #4405).
//!
//! Exercises account-signed `device.add` / `device.revoke` folding invariants,
//! foreign-signer and self-as-device rejection, JSON serde round-trips,
//! Unix `FileKeyCustody` create/load/no-overwrite/idempotent-destroy/permission
//! tightening invariants, and composed custody-backed device delegation lifecycles.

use std::collections::BTreeSet;

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use proptest::prelude::*;

#[cfg(unix)]
use ed25519_dalek::SigningKey;
#[cfg(unix)]
use id_core::setup_ceremony::KeyCustody;
#[cfg(unix)]
use id_store::setup_custody::FileKeyCustody;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;

#[derive(Clone, Debug)]
enum Op {
    Add(u8),
    Revoke(u8),
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0u8..8u8).prop_map(Op::Add),
        (0u8..8u8).prop_map(Op::Revoke),
    ]
}

fn device_key(idx: u8) -> String {
    format!("device-key-{idx}")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_device_set_add_revoke_idempotence_and_count_invariant(
        account_id in "[a-z0-9]{4,12}",
        ops in prop::collection::vec(arb_op(), 1..48),
    ) {
        let account = format!("acct-{account_id}");
        let mut set = DeviceSet::new(account.clone());
        let mut model = BTreeSet::new();

        for (step, op) in ops.iter().enumerate() {
            let event_id = format!("evt-{step}");
            match op {
                Op::Add(idx) => {
                    let dev = device_key(*idx);
                    let delegation = DeviceDelegation::add(
                        event_id,
                        account.clone(),
                        dev.clone(),
                        account.clone(),
                    );
                    prop_assert!(delegation.is_account_signed());
                    let outcome = set.apply(&delegation);
                    let expected = if model.insert(dev.clone()) {
                        DelegationOutcome::Added
                    } else {
                        DelegationOutcome::AlreadyAuthorised
                    };
                    prop_assert_eq!(outcome, expected);
                    prop_assert!(set.is_authorised(&dev));
                }
                Op::Revoke(idx) => {
                    let dev = device_key(*idx);
                    let delegation = DeviceDelegation::revoke(
                        event_id,
                        account.clone(),
                        dev.clone(),
                        account.clone(),
                    );
                    prop_assert!(delegation.is_account_signed());
                    let outcome = set.apply(&delegation);
                    let expected = if model.remove(&dev) {
                        DelegationOutcome::Revoked
                    } else {
                        DelegationOutcome::NotAuthorised
                    };
                    prop_assert_eq!(outcome, expected);
                    prop_assert!(!set.is_authorised(&dev));
                }
            }
            prop_assert_eq!(set.device_count(), model.len());
            prop_assert_eq!(&set.devices, &model);
        }
    }

    #[test]
    fn prop_device_set_rejects_foreign_signer_other_account_and_self_device(
        account_id in "[a-z0-9]{4,10}",
        other_id in "[a-z0-9]{4,10}",
        dev_idx in 0u8..8u8,
        is_add in any::<bool>(),
    ) {
        let account = format!("acct-{account_id}");
        let other_account = format!("other-{other_id}");
        let foreign_signer = format!("foreign-{other_id}");
        let dev = device_key(dev_idx);

        let mut set = DeviceSet::new(account.clone());
        let seed_add = DeviceDelegation::add("evt-seed", account.clone(), dev.clone(), account.clone());
        prop_assert_eq!(set.apply(&seed_add), DelegationOutcome::Added);
        let snapshot = set.clone();

        // Foreign signer on the right account must be rejected without mutating the set.
        let foreign = if is_add {
            DeviceDelegation::add("evt-foreign", account.clone(), dev.clone(), foreign_signer.clone())
        } else {
            DeviceDelegation::revoke("evt-foreign", account.clone(), dev.clone(), foreign_signer.clone())
        };
        prop_assert!(!foreign.is_account_signed());
        prop_assert_eq!(set.apply(&foreign), DelegationOutcome::RejectedForeignSigner);
        prop_assert_eq!(&set, &snapshot);

        // Self-signed delegation for a different account must also be rejected as foreign.
        let wrong_account = if is_add {
            DeviceDelegation::add("evt-other", other_account.clone(), dev.clone(), other_account.clone())
        } else {
            DeviceDelegation::revoke("evt-other", other_account.clone(), dev.clone(), other_account.clone())
        };
        prop_assert!(wrong_account.is_account_signed());
        prop_assert_eq!(set.apply(&wrong_account), DelegationOutcome::RejectedForeignSigner);
        prop_assert_eq!(&set, &snapshot);

        // Account-signed self-as-device delegation must be rejected.
        let self_device = if is_add {
            DeviceDelegation::add("evt-self", account.clone(), account.clone(), account.clone())
        } else {
            DeviceDelegation::revoke("evt-self", account.clone(), account.clone(), account.clone())
        };
        prop_assert!(self_device.is_account_signed());
        prop_assert_eq!(set.apply(&self_device), DelegationOutcome::RejectedSelfAsDevice);
        prop_assert!(!set.is_authorised(&account));
        prop_assert_eq!(&set, &snapshot);

        // Foreign signer + self-as-device reports RejectedForeignSigner first.
        let foreign_self = DeviceDelegation::add("evt-foreign-self", account.clone(), account, foreign_signer);
        prop_assert_eq!(set.apply(&foreign_self), DelegationOutcome::RejectedForeignSigner);
        prop_assert_eq!(&set, &snapshot);
    }

    #[test]
    fn prop_device_set_remove_account_and_serde_roundtrip(
        account_id in "[a-z0-9]{4,10}",
        devices in prop::collection::btree_set(0u8..12u8, 0..10),
    ) {
        let account = format!("acct-{account_id}");
        let mut set = DeviceSet::new(account.clone());

        for (i, idx) in devices.iter().enumerate() {
            let dev = device_key(*idx);
            let add = DeviceDelegation::add(format!("evt-add-{i}"), account.clone(), dev, account.clone());
            let encoded = serde_json::to_string(&add)
                .map_err(|err| TestCaseError::fail(format!("serialize delegation: {err}")))?;
            prop_assert!(encoded.contains("\"kind\":\"add\""));
            let decoded: DeviceDelegation = serde_json::from_str(&encoded)
                .map_err(|err| TestCaseError::fail(format!("deserialize delegation: {err}")))?;
            prop_assert_eq!(&decoded, &add);
            prop_assert_eq!(decoded.kind, DeviceDelegationKind::Add);
            prop_assert_eq!(set.apply(&decoded), DelegationOutcome::Added);
        }

        let revoke_sample = DeviceDelegation::revoke("evt-rev", account.clone(), device_key(99), account);
        let rev_json = serde_json::to_string(&revoke_sample)
            .map_err(|err| TestCaseError::fail(format!("serialize revoke: {err}")))?;
        prop_assert!(rev_json.contains("\"kind\":\"revoke\""));
        let rev_decoded: DeviceDelegation = serde_json::from_str(&rev_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize revoke: {err}")))?;
        prop_assert_eq!(rev_decoded, revoke_sample);

        let set_json = serde_json::to_string(&set)
            .map_err(|err| TestCaseError::fail(format!("serialize set: {err}")))?;
        let set_decoded: DeviceSet = serde_json::from_str(&set_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize set: {err}")))?;
        prop_assert_eq!(&set_decoded, &set);
        prop_assert_eq!(set.device_count(), devices.len());

        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
        for idx in &devices {
            prop_assert!(!set.is_authorised(&device_key(*idx)));
        }
    }
}

#[cfg(unix)]
proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_file_key_custody_lifecycle_no_overwrite_and_idempotent_destroy(
        seed1 in prop::array::uniform32(any::<u8>()),
        seed2 in prop::array::uniform32(any::<u8>()),
        file_stem in "[a-z0-9]{4,10}",
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let key_path = dir.path().join(format!("key-{file_stem}"));
        let mut custody = FileKeyCustody::new(key_path.clone());
        prop_assert_eq!(custody.path(), key_path.as_path());

        // Absent key file loads as None and destroy is idempotent.
        let initial = custody
            .load()
            .map_err(|err| TestCaseError::fail(format!("initial load: {err}")))?;
        prop_assert!(initial.is_none());
        custody
            .destroy()
            .map_err(|err| TestCaseError::fail(format!("initial destroy: {err}")))?;

        let key1 = SigningKey::from_bytes(&seed1);
        let key2 = SigningKey::from_bytes(&seed2);
        custody
            .create(&key1)
            .map_err(|err| TestCaseError::fail(format!("create key1: {err}")))?;

        let mode = fs::metadata(custody.path())
            .map_err(|err| TestCaseError::fail(format!("metadata: {err}")))?
            .permissions()
            .mode()
            & 0o777;
        prop_assert_eq!(mode, 0o600);

        let loaded = custody
            .load()
            .map_err(|err| TestCaseError::fail(format!("load key1: {err}")))?;
        prop_assert_eq!(loaded.map(|k| k.to_bytes()), Some(seed1));

        // Second create must never overwrite the held key.
        prop_assert!(custody.create(&key2).is_err());
        let still_key1 = custody
            .load()
            .map_err(|err| TestCaseError::fail(format!("reload key1: {err}")))?;
        prop_assert_eq!(still_key1.map(|k| k.to_bytes()), Some(seed1));

        // Destroy removes the file and can be safely repeated.
        custody
            .destroy()
            .map_err(|err| TestCaseError::fail(format!("destroy: {err}")))?;
        prop_assert!(!custody.path().exists());
        custody
            .destroy()
            .map_err(|err| TestCaseError::fail(format!("repeat destroy: {err}")))?;
        let after_destroy = custody
            .load()
            .map_err(|err| TestCaseError::fail(format!("load after destroy: {err}")))?;
        prop_assert!(after_destroy.is_none());
    }

    #[test]
    fn prop_file_key_custody_rejects_bad_lengths_and_tightens_perms(
        seed in prop::array::uniform32(any::<u8>()),
        bad_bytes in prop_oneof![
            prop::collection::vec(any::<u8>(), 0..32),
            prop::collection::vec(any::<u8>(), 33..96),
        ],
        loose_mode in prop_oneof![Just(0o640u32), Just(0o644u32), Just(0o660u32), Just(0o666u32)],
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;

        // Any file whose length is not 32 bytes must be refused.
        let bad_path = dir.path().join("bad-len.key");
        fs::write(&bad_path, &bad_bytes)
            .map_err(|err| TestCaseError::fail(format!("write bad key: {err}")))?;
        let bad_custody = FileKeyCustody::new(bad_path);
        prop_assert!(bad_custody.load().is_err());

        // A valid 32-byte key file with group/world permissions must be tightened to 0600 on load.
        let good_path = dir.path().join("loose.key");
        fs::write(&good_path, seed)
            .map_err(|err| TestCaseError::fail(format!("write good key: {err}")))?;
        fs::set_permissions(&good_path, fs::Permissions::from_mode(loose_mode))
            .map_err(|err| TestCaseError::fail(format!("chmod loose: {err}")))?;

        let good_custody = FileKeyCustody::new(good_path.clone());
        let loaded = good_custody
            .load()
            .map_err(|err| TestCaseError::fail(format!("load tightened key: {err}")))?;
        prop_assert_eq!(loaded.map(|k| k.to_bytes()), Some(seed));

        let tightened_mode = fs::metadata(&good_path)
            .map_err(|err| TestCaseError::fail(format!("metadata after load: {err}")))?
            .permissions()
            .mode()
            & 0o777;
        prop_assert_eq!(tightened_mode, 0o600);
    }

    #[test]
    fn prop_custody_backed_account_and_device_delegation_lifecycle(
        acct_seed in prop::array::uniform32(any::<u8>()),
        dev_seed in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(acct_seed != dev_seed);

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let mut acct_custody = FileKeyCustody::new(dir.path().join("account.key"));
        let mut dev_custody = FileKeyCustody::new(dir.path().join("device.key"));

        let acct_key = SigningKey::from_bytes(&acct_seed);
        let dev_key = SigningKey::from_bytes(&dev_seed);
        acct_custody
            .create(&acct_key)
            .map_err(|err| TestCaseError::fail(format!("create acct key: {err}")))?;
        dev_custody
            .create(&dev_key)
            .map_err(|err| TestCaseError::fail(format!("create dev key: {err}")))?;

        let loaded_acct = acct_custody
            .load()
            .map_err(|err| TestCaseError::fail(format!("load acct key: {err}")))?
            .ok_or_else(|| TestCaseError::fail(String::from("account key missing after create")))?;
        let loaded_dev = dev_custody
            .load()
            .map_err(|err| TestCaseError::fail(format!("load dev key: {err}")))?
            .ok_or_else(|| TestCaseError::fail(String::from("device key missing after create")))?;

        let acct_hex = hex::encode(loaded_acct.verifying_key().to_bytes());
        let dev_hex = hex::encode(loaded_dev.verifying_key().to_bytes());
        prop_assume!(acct_hex != dev_hex);

        let mut set = DeviceSet::new(acct_hex.clone());

        // Device cannot authorise itself.
        let self_signed_by_device = DeviceDelegation::add(
            "evt-dev-forged",
            acct_hex.clone(),
            dev_hex.clone(),
            dev_hex.clone(),
        );
        prop_assert_eq!(set.apply(&self_signed_by_device), DelegationOutcome::RejectedForeignSigner);
        prop_assert_eq!(set.device_count(), 0);

        // Account authorises the custody-backed device key.
        let acct_add = DeviceDelegation::add(
            "evt-acct-add",
            acct_hex.clone(),
            dev_hex.clone(),
            acct_hex.clone(),
        );
        prop_assert_eq!(set.apply(&acct_add), DelegationOutcome::Added);
        prop_assert!(set.is_authorised(&dev_hex));
        prop_assert_eq!(set.device_count(), 1);

        // Removing the account and destroying device custody leaves no active custody or delegation.
        set.remove_account();
        dev_custody
            .destroy()
            .map_err(|err| TestCaseError::fail(format!("destroy dev key: {err}")))?;
        prop_assert!(!set.is_authorised(&dev_hex));
        prop_assert_eq!(set.device_count(), 0);
        let reloaded_dev = dev_custody
            .load()
            .map_err(|err| TestCaseError::fail(format!("reload destroyed dev key: {err}")))?;
        prop_assert!(reloaded_dev.is_none());
    }
}
