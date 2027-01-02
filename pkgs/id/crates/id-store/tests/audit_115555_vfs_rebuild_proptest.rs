#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::vfs_rebuild` (run 115555).
//!
//! Covers `BucketObjects` `BTreeMap` prefix-listing and lookup invariants,
//! `rebuild` fail-closed behavior on empty/disjoint buckets and unsealed
//! pinned epochs, and `RebuildError::Manifest` rejection on corrupt manifest
//! payloads.

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;
use id_store::vfs_manifest::{EpochKey, Layout};
use id_store::vfs_rebuild::{BucketObjects, RebuildError, rebuild};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_btreemap_bucket_objects_list_matches_exact_prefix_and_sorted_order(
        entries in proptest::collection::btree_map("[a-z0-9/_-]{1,24}", proptest::collection::vec(any::<u8>(), 0..32), 0..30),
        prefix in "[a-z0-9/_-]{0,8}",
    ) {
        let listed = BucketObjects::list(&entries, &prefix);
        let expected: Vec<String> = entries
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect();
        prop_assert_eq!(&listed, &expected);

        for key in &listed {
            prop_assert_eq!(BucketObjects::get(&entries, key), entries.get(key).cloned());
        }
    }

    #[test]
    fn prop_rebuild_empty_or_non_manifest_objects_returns_no_manifest(
        ns in "[a-z0-9_-]{1,12}",
        tenant in "[a-z0-9_-]{1,12}",
        generation in any::<u64>(),
        extra_bytes in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let layout = Layout::new(&ns, &tenant);
        let epoch = EpochKey::snapshot(generation);
        // Parquet export under manifests prefix is not a manifest.json and must be ignored.
        bucket.insert(layout.snapshot_object_key(epoch), extra_bytes);

        let dispatch = ProfileDispatch::default();
        prop_assert_eq!(
            rebuild(&bucket, &ns, &tenant, None, &dispatch).unwrap_err(),
            RebuildError::NoManifest
        );
        prop_assert_eq!(
            rebuild(&bucket, &ns, &tenant, Some(epoch), &dispatch).unwrap_err(),
            RebuildError::NoManifest
        );
    }

    #[test]
    fn prop_rebuild_rejects_corrupt_manifest_bytes_and_unsealed_pinned_epoch(
        ns in "[a-z0-9_-]{1,12}",
        tenant in "[a-z0-9_-]{1,12}",
        gen_a in 0u64..1000u64,
        gen_b in 0u64..1000u64,
        corrupt in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(gen_a != gen_b);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let layout = Layout::new(&ns, &tenant);
        let epoch_a = EpochKey::snapshot(gen_a);
        let epoch_b = EpochKey::snapshot(gen_b);
        let key_a = layout.manifest_key(epoch_a);
        bucket.insert(key_a.clone(), corrupt);

        let dispatch = ProfileDispatch::default();
        let err = rebuild(&bucket, &ns, &tenant, Some(epoch_a), &dispatch).unwrap_err();
        let manifest_refused =
            matches!(err, RebuildError::Manifest { ref key, .. } if key == &key_a);
        prop_assert!(manifest_refused);

        let unsealed_err = rebuild(&bucket, &ns, &tenant, Some(epoch_b), &dispatch).unwrap_err();
        prop_assert_eq!(unsealed_err, RebuildError::NoManifest);
    }
}
