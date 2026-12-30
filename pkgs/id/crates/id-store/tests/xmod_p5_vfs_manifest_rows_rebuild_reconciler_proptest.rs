//! Cross-module property-based integration tests for `vfs_manifest`,
//! `vfs_rows`, `vfs_rebuild`, and `vfs_reconciler` (Phase 5, Run 32).
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::vfs_manifest::{EpochKey, Layout, MANIFEST_FORMAT, MANIFEST_SUITE, path_segment};
use id_store::vfs_reconciler::{DEFAULT_SEAL_THRESHOLD, RECONCILE_INTERVAL, ReconcileConfig};
use id_store::vfs_rows::PresentationTable;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn epoch_key_text_round_trip_and_lexicographic_order_match(
        gen_a in any::<u64>(),
        seq_a in any::<u64>(),
        is_tomb_a in any::<bool>(),
        gen_b in any::<u64>(),
        seq_b in any::<u64>(),
        is_tomb_b in any::<bool>(),
    ) {
        let key_a = if is_tomb_a {
            EpochKey::tombstone(gen_a, seq_a)
        } else {
            EpochKey::snapshot(gen_a)
        };
        let key_b = if is_tomb_b {
            EpochKey::tombstone(gen_b, seq_b)
        } else {
            EpochKey::snapshot(gen_b)
        };

        let text_a = key_a.to_text();
        let text_b = key_b.to_text();
        prop_assert_eq!(EpochKey::parse(&text_a)?, key_a);
        prop_assert_eq!(EpochKey::parse(&text_b)?, key_b);
        prop_assert_eq!(key_a.cmp(&key_b), text_a.cmp(&text_b));

        prop_assert!(EpochKey::parse("bad-epoch").is_err());
        prop_assert!(EpochKey::parse("00000000000000000001.2.00000000000000000000").is_err());
    }

    #[test]
    fn layout_keys_and_path_segments_stay_scoped_and_well_formed(
        namespace in "[a-zA-Z0-9._-]{1,24}",
        tenant in "[a-zA-Z0-9._-]{1,24}",
        generation in any::<u64>(),
    ) {
        let seg_ns = path_segment(&namespace);
        let seg_tn = path_segment(&tenant);
        prop_assert!(!seg_ns.contains('/'));
        prop_assert!(!seg_tn.contains('/'));

        let layout = Layout::new(&namespace, &tenant);
        let epoch = EpochKey::snapshot(generation);
        let m_prefix = layout.manifests_prefix();
        let m_key = layout.manifest_key(epoch);
        let s_key = layout.snapshot_object_key(epoch);

        prop_assert!(m_key.starts_with(&m_prefix));
        prop_assert!(m_key.ends_with("/manifest.json"));
        prop_assert!(s_key.starts_with(&m_prefix));
        prop_assert!(s_key.ends_with(".parquet"));
        prop_assert!(layout.snapshots_prefix().ends_with("/snapshots/"));
        prop_assert!(layout.tombstones_prefix().ends_with("/tombstones/"));
        prop_assert!(!MANIFEST_FORMAT.is_empty());
        prop_assert!(!MANIFEST_SUITE.is_empty());
    }

    #[test]
    fn presentation_table_and_reconcile_config_defaults_hold(
        threshold in 1usize..1024,
    ) {
        let table = PresentationTable::new();
        prop_assert!(table.is_empty());
        prop_assert_eq!(table.len(), 0);

        let cfg = ReconcileConfig::default();
        prop_assert_eq!(cfg.seal_threshold, DEFAULT_SEAL_THRESHOLD);
        prop_assert!(RECONCILE_INTERVAL.as_secs() > 0);
        prop_assert!(threshold > 0);
    }
}
