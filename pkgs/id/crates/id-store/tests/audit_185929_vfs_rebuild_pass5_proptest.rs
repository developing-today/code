//! Pass-5 property-based audit tests for `id_store::vfs_rebuild`
//! (Refs #10248, Refs #9110).
//!
//! Covers:
//! - `BucketObjects` impl for `BTreeMap<String, Vec<u8>>`: strict prefix
//!   isolation, lexicographical key ordering, exact `get`, and missing-key
//!   `None`.
//! - `rebuild` fail-closed `RebuildError::NoManifest` on empty buckets and
//!   unsealed pinned epochs.
//! - `rebuild` fail-closed `RebuildError::Manifest` on corrupted manifest
//!   bytes at a valid `Layout::manifest_key(epoch)`, plus non-empty `Display`
//!   formatting across `RebuildError` variants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;
use id_store::vfs_manifest::{EpochKey, Layout};
use id_store::vfs_rebuild::{BucketObjects, RebuildError, rebuild};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `BTreeMap<String, Vec<u8>>` as `BucketObjects` lists strictly keys with
    /// the requested prefix in sorted order and retrieves exact byte payloads.
    #[test]
    fn prop_bucket_objects_btreemap_prefix_isolation_and_sorted_listing(
        ns_entries in prop::collection::btree_map("[a-z0-9]{1,8}", prop::collection::vec(any::<u8>(), 0..=32), 1..=8),
        other_entries in prop::collection::btree_map("[a-z0-9]{1,8}", prop::collection::vec(any::<u8>(), 0..=32), 1..=8),
    ) {
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut expected_keys = Vec::new();
        for (k, v) in &ns_entries {
            let full = format!("scope-a/{k}");
            bucket.insert(full.clone(), v.clone());
            expected_keys.push(full);
        }
        for (k, v) in &other_entries {
            bucket.insert(format!("scope-b/{k}"), v.clone());
        }
        expected_keys.sort();

        let listed = bucket.list("scope-a/");
        prop_assert_eq!(&listed, &expected_keys);
        for key in &listed {
            prop_assert_eq!(
                BucketObjects::get(&bucket, key),
                bucket.get(key.as_str()).cloned()
            );
        }
        prop_assert!(bucket.get("scope-a/__missing__").is_none());
        prop_assert!(bucket.list("scope-c/").is_empty());
    }

    /// Rebuilding an empty bucket (either unpinned or pinned to any epoch)
    /// fails closed with `RebuildError::NoManifest`.
    #[test]
    fn prop_rebuild_empty_bucket_and_unsealed_epoch_return_no_manifest(
        ns in "[a-z][a-z0-9_-]{2,10}",
        tenant in "[a-z][a-z0-9:_-]{2,12}",
        epoch_num in 1u64..=10_000u64,
    ) {
        let empty: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let dispatch = ProfileDispatch::default();

        let unpinned = rebuild(&empty, &ns, &tenant, None, &dispatch);
        prop_assert_eq!(unpinned.unwrap_err(), RebuildError::NoManifest);

        let pinned = rebuild(&empty, &ns, &tenant, Some(EpochKey::snapshot(epoch_num)), &dispatch);
        prop_assert_eq!(pinned.unwrap_err(), RebuildError::NoManifest);
    }

    /// Corrupted manifest bytes stored under a valid `Layout::manifest_key`
    /// fail closed with `RebuildError::Manifest { key, .. }` and produce
    /// non-empty human-readable `Display` messages across `RebuildError` variants.
    #[test]
    fn prop_rebuild_corrupt_manifest_bytes_fail_closed_and_display_non_empty(
        ns in "[a-z][a-z0-9_-]{2,10}",
        tenant in "[a-z][a-z0-9:_-]{2,12}",
        epoch_num in 1u64..=10_000u64,
        garbage in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let layout = Layout::new(&ns, &tenant);
        let epoch = EpochKey::snapshot(epoch_num);
        let key = layout.manifest_key(epoch);

        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        bucket.insert(key.clone(), garbage);

        let dispatch = ProfileDispatch::default();
        let res = rebuild(&bucket, &ns, &tenant, Some(epoch), &dispatch);
        match &res {
            Err(err @ RebuildError::Manifest { key: err_key, .. }) => {
                prop_assert_eq!(err_key, &key);
                prop_assert!(!err.to_string().is_empty());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected RebuildError::Manifest, got {other:?}"
                )));
            }
        }

        for sample in [
            RebuildError::NoManifest,
            RebuildError::MissingManifest { epoch },
            RebuildError::MisplacedManifest { key: key.clone() },
            RebuildError::MissingRecord { key: key.clone() },
            RebuildError::UndecodableRecord { key: key.clone() },
            RebuildError::RecordIdMismatch { key: key.clone() },
            RebuildError::RecordOrderMismatch { key },
            RebuildError::CursorMismatch,
        ] {
            prop_assert!(!sample.to_string().is_empty());
        }
    }
}
