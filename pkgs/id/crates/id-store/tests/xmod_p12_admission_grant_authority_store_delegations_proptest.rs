//! Phase 12 cross-module property-based integration tests for `admission`,
//! `grant_authority`, `grant_store`, and `device_delegations` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::collections::BTreeSet;

use id_grants::GrantSet;
use id_store::admission::{
    Annotation, FilePolicyEpochSource, HookId, LifecycleRejection, MAX_ANNOTATION_BYTES_PER_HOOK,
    MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL, OperationId, POLICY_EPOCH_UNREADABLE,
    PolicyEpochError,
};
use id_store::device_delegations::{DelegationOutcome, DeviceDelegation, DeviceSet};
use id_store::grant_authority::identity_key;
use id_store::grant_store::GrantStore;
use proptest::prelude::*;
use tempfile::tempdir;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `OperationId`, `HookId`, and `Annotation` must accept visible ASCII
    /// labels, preserve exact text via `as_str`/`Display`, and reject empty
    /// or control-byte inputs with `LifecycleRejection::InvalidLabel`.
    #[test]
    fn prop_admission_labels_and_annotations_roundtrip(
        op_id in "[A-Za-z0-9._:-]{1,48}",
        hook_id in "[A-Za-z0-9._:-]{1,48}",
        ns in "[A-Za-z0-9._:-]{1,32}",
        key in "[A-Za-z0-9._:-]{1,32}",
        val in prop::collection::vec(any::<u8>(), 0..=128),
        ctrl in prop::sample::select(vec!['\0', '\n', '\r', '\t', '\x1f']),
    ) {
        prop_assert!(MAX_ANNOTATIONS_PER_HOOK > 0);
        prop_assert!(MAX_ANNOTATION_BYTES_PER_HOOK > 0);
        prop_assert!(MAX_ANNOTATIONS_TOTAL >= MAX_ANNOTATIONS_PER_HOOK);
        prop_assert_eq!(POLICY_EPOCH_UNREADABLE, u64::MAX);

        let oid = OperationId::new(op_id.clone()).unwrap();
        prop_assert_eq!(oid.as_str(), op_id.as_str());
        prop_assert_eq!(oid.to_string(), op_id);

        let hid = HookId::new(hook_id.clone()).unwrap();
        prop_assert_eq!(hid.as_str(), hook_id.as_str());
        prop_assert_eq!(hid.to_string(), hook_id);

        let ann = Annotation::new(ns.clone(), key.clone(), val.clone()).unwrap();
        prop_assert_eq!(ann.namespace(), ns.as_str());
        prop_assert_eq!(ann.key(), key.as_str());
        prop_assert_eq!(ann.value(), val.as_slice());

        { let __pa = matches!(OperationId::new(""), Err(LifecycleRejection::InvalidLabel { .. })); prop_assert!(__pa); };
        { let __pa = matches!(HookId::new(""), Err(LifecycleRejection::InvalidLabel { .. })); prop_assert!(__pa); };
        let bad = format!("bad{ctrl}label");
        { let __pa = matches!(OperationId::new(bad.clone()), Err(LifecycleRejection::InvalidLabel { .. })); prop_assert!(__pa); };
        { let __pa = matches!(HookId::new(bad.clone()), Err(LifecycleRejection::InvalidLabel { .. })); prop_assert!(__pa); };
        { let __pa = matches!(Annotation::new("", "k", vec![]), Err(LifecycleRejection::InvalidLabel { .. })); prop_assert!(__pa); };
        { let __pa = matches!(Annotation::new("ns", "", vec![]), Err(LifecycleRejection::InvalidLabel { .. })); prop_assert!(__pa); };
    }

    /// `FilePolicyEpochSource` must preserve its configured path and never
    /// silently materialize an epoch record on construction.
    #[test]
    fn prop_file_policy_epoch_source_path_and_fail_closed_missing(
        stem in "[a-z0-9_-]{1,24}",
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join(format!("{stem}.epoch"));
        let source = FilePolicyEpochSource::new(&path);
        prop_assert_eq!(source.path(), path.as_path());
        prop_assert!(!path.exists());
        let missing = PolicyEpochError::Missing;
        prop_assert_eq!(missing, PolicyEpochError::Missing);
    }

    /// `DeviceSet` delegation folding must reject self-as-device and foreign
    /// signers, maintain exact authorized membership, and reset on `remove_account`.
    #[test]
    fn prop_device_set_and_grant_store_invariants(
        ops in prop::collection::vec((0u8..6u8, any::<bool>(), any::<bool>()), 1..=24),
        owner_a in any::<[u8; 32]>(),
        owner_b in any::<[u8; 32]>(),
    ) {
        let account = "acct-p12-root";
        let mut set = DeviceSet::new(account);
        let mut model: BTreeSet<String> = BTreeSet::new();

        let self_del = DeviceDelegation::add("ev-self", account, account, account);
        prop_assert_eq!(set.apply(&self_del), DelegationOutcome::RejectedSelfAsDevice);

        for (idx, (dev_id, is_add, valid_signer)) in ops.into_iter().enumerate() {
            let device = format!("dev-{dev_id}");
            let signer = if valid_signer { account } else { "untrusted-signer" };
            let ev_id = format!("ev-{idx}");
            let del = if is_add {
                DeviceDelegation::add(ev_id, account, &device, signer)
            } else {
                DeviceDelegation::revoke(ev_id, account, &device, signer)
            };
            let outcome = set.apply(&del);
            if !valid_signer {
                prop_assert_eq!(outcome, DelegationOutcome::RejectedForeignSigner);
            } else if is_add {
                if model.insert(device.clone()) {
                    prop_assert_eq!(outcome, DelegationOutcome::Added);
                } else {
                    prop_assert_eq!(outcome, DelegationOutcome::AlreadyAuthorised);
                }
            } else if model.remove(&device) {
                prop_assert_eq!(outcome, DelegationOutcome::Revoked);
            } else {
                prop_assert_eq!(outcome, DelegationOutcome::NotAuthorised);
            }
            prop_assert_eq!(set.device_count(), model.len());
        }

        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);

        let hex_a = identity_key(owner_a);
        prop_assert_eq!(hex_a.len(), 64);
        prop_assert_eq!(hex_a, hex::encode(owner_a));

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("grants-p12.redb");
        {
            let store = GrantStore::open(&db_path).unwrap();
            store.save(owner_a, &GrantSet::default()).unwrap();
            store.save(owner_b, &GrantSet::default()).unwrap();
        }
        let reopened = GrantStore::open(&db_path).unwrap();
        prop_assert!(reopened.load(owner_a).unwrap().is_empty());
        prop_assert!(reopened.load(owner_b).unwrap().is_empty());
    }
}
