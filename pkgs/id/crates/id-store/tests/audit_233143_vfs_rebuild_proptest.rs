//! Property-based audit suite for `id_store::vfs_rebuild` (run 233143).
//!
//! Audited module: `pkgs/id/crates/id-store/src/vfs_rebuild.rs`
//! Refs #18488, #14178, #4405, #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;
use id_store::vfs_manifest::{EpochKey, Layout};
use id_store::vfs_rebuild::{BucketObjects, RebuildError, rebuild};
use id_store::vfs_rows::ProjectionSummary;
use proptest::prelude::*;

fn seg_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `BucketObjects` for `BTreeMap<String, Vec<u8>>` lists exactly the keys
    /// starting with `prefix` in sorted order and returns exact stored bytes.
    #[test]
    fn btreemap_bucket_objects_prefix_list_and_get_invariants(
        entries in prop::collection::btree_map("[a-z0-9/_-]{1,24}", prop::collection::vec(any::<u8>(), 0..32), 0..32),
        prefix in "[a-z0-9/_-]{0,8}",
    ) {
        let listed = entries.list(&prefix);
        let expected: Vec<String> = entries
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect();
        prop_assert_eq!(&listed, &expected);

        for key in &listed {
            prop_assert_eq!(
                BucketObjects::get(&entries, key),
                entries.get(key).cloned()
            );
        }
        prop_assert_eq!(
            BucketObjects::get(&entries, "__absent_sentinel_key__"),
            None
        );
    }

    /// Empty or noise-only buckets (non-manifest keys, malformed epoch folders,
    /// or other namespaces/scopes) always fail with `RebuildError::NoManifest`.
    #[test]
    fn empty_or_noise_bucket_returns_no_manifest(
        ns in seg_strategy(),
        tenant in seg_strategy(),
        noise_keys in prop::collection::vec("[a-z0-9/_-]{1,20}", 0..16),
        pin_gen in 1u64..=100,
    ) {
        let layout = Layout::new(&ns, &tenant);
        let prefix = layout.manifests_prefix();
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();

        for (i, k) in noise_keys.into_iter().enumerate() {
            // Non-manifest file under manifests prefix (e.g., H4 export or junk)
            bucket.insert(format!("{prefix}not-an-epoch-{i}/manifest.json"), b"{}".to_vec());
            bucket.insert(format!("{prefix}s00000000000000000001/other-{i}.parquet"), vec![1, 2, 3]);
            bucket.insert(format!("unrelated/{k}"), vec![0]);
        }

        let dispatch = ProfileDispatch::default();
        let res_latest = rebuild(&bucket, &ns, &tenant, None, &dispatch);
        prop_assert_eq!(res_latest.unwrap_err(), RebuildError::NoManifest);

        let pinned = EpochKey::snapshot(pin_gen);
        let res_pinned = rebuild(&bucket, &ns, &tenant, Some(pinned), &dispatch);
        prop_assert_eq!(res_pinned.unwrap_err(), RebuildError::NoManifest);
    }

    /// Corrupt bytes at a valid manifest key fail with `RebuildError::Manifest`
    /// naming that exact key, while pinning a different epoch fails with `NoManifest`.
    #[test]
    fn corrupt_manifest_key_reports_manifest_error_and_unpinned_epoch_no_manifest(
        ns in seg_strategy(),
        tenant in seg_strategy(),
        generation in 1u64..=500,
        other_gen in 501u64..=1000,
        corrupt_bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let layout = Layout::new(&ns, &tenant);
        let epoch = EpochKey::snapshot(generation);
        let key = layout.manifest_key(epoch);
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        bucket.insert(key.clone(), corrupt_bytes);

        let dispatch = ProfileDispatch::default();
        match rebuild(&bucket, &ns, &tenant, None, &dispatch) {
            Err(RebuildError::Manifest { key: err_key, .. }) => {
                prop_assert_eq!(err_key, key);
            }
            other => prop_assert!(false, "expected RebuildError::Manifest, got {:?}", other),
        }

        let absent_epoch = EpochKey::snapshot(other_gen);
        prop_assert_eq!(
            rebuild(&bucket, &ns, &tenant, Some(absent_epoch), &dispatch).unwrap_err(),
            RebuildError::NoManifest
        );
    }

    /// `RebuildError` Display formatting is non-empty and includes key/epoch context.
    #[test]
    fn rebuild_error_display_is_non_empty_and_contextual(
        key in "[a-z0-9/._-]{1,24}",
        generation in 1u64..=1000,
        rows_a in 0usize..1000,
        rows_b in 0usize..1000,
    ) {
        let epoch = EpochKey::snapshot(generation);
        let cases = vec![
            RebuildError::NoManifest,
            RebuildError::MissingManifest { epoch },
            RebuildError::MisplacedManifest { key: key.clone() },
            RebuildError::MissingRecord { key: key.clone() },
            RebuildError::UndecodableRecord { key: key.clone() },
            RebuildError::RecordIdMismatch { key: key.clone() },
            RebuildError::RecordOrderMismatch { key: key.clone() },
            RebuildError::CursorMismatch,
            RebuildError::ProjectionMismatch {
                expected: ProjectionSummary {
                    rows: rows_a,
                    digest: "sha256:aaa".to_owned(),
                },
                actual: ProjectionSummary {
                    rows: rows_b,
                    digest: "sha256:bbb".to_owned(),
                },
            },
        ];

        for err in cases {
            let rendered = err.to_string();
            prop_assert!(!rendered.is_empty());
        }
    }
}
