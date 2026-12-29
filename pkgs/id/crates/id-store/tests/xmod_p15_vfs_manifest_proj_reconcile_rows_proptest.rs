//! Phase 15 Part 2 cross-module property-based tests for `vfs_manifest`,
//! `vfs_projector`, `vfs_rebuild`, `vfs_reconciler`, and `vfs_rows` (`Refs #4405`).
//!
//! Validates:
//! - [`EpochKey`] text round-trips, order preservation, and [`Layout`] key scoping.
//! - [`ReferenceSignal`] canonical JSON determinism and `outbox_key()` field fidelity.
//! - [`in_prefix_range`] / [`prefix_successor`] UTF-8 range bounds and [`ReconcileConfig`] defaults.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::vfs_manifest::{EpochKey, Layout, MANIFEST_FORMAT, MANIFEST_SUITE, path_segment};
use id_store::vfs_projector::{
    MAX_CHUNK, MAX_RETRIES, REFERENCE_FORMAT, ReferenceSignal, SignalKind,
};
use id_store::vfs_reconciler::{DEFAULT_SEAL_THRESHOLD, RECONCILE_INTERVAL, ReconcileConfig};
use id_store::vfs_rows::{
    PresentationTable, VFS_METADATA_VIEW_KEY, in_prefix_range, prefix_successor,
};
use proptest::prelude::*;

fn ident(min: usize, max: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')],
        min..=max,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `EpochKey` encoding must round-trip losslessly and preserve exact lexicographic
    /// ordering while `Layout` keeps manifest and snapshot keys under `manifests_prefix`.
    #[test]
    fn vfs_epoch_key_order_preservation_and_layout_scoping(
        gen_a in any::<u64>(),
        seq_a in any::<u64>(),
        is_tomb_a in any::<bool>(),
        gen_b in any::<u64>(),
        seq_b in any::<u64>(),
        is_tomb_b in any::<bool>(),
        namespace in ident(1, 24),
        tenant in ident(1, 24),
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
        prop_assert_eq!(EpochKey::parse(&text_a).unwrap(), key_a);
        prop_assert_eq!(EpochKey::parse(&text_b).unwrap(), key_b);
        prop_assert_eq!(key_a.cmp(&key_b), text_a.cmp(&text_b));
        prop_assert!(EpochKey::parse("invalid-epoch").is_err());

        prop_assert!(!path_segment(&namespace).contains('/'));
        prop_assert!(!path_segment(&tenant).contains('/'));

        let layout = Layout::new(&namespace, &tenant);
        let prefix = layout.manifests_prefix();
        let m_key = layout.manifest_key(key_a);
        let s_key = layout.snapshot_object_key(key_a);
        prop_assert!(m_key.starts_with(&prefix));
        prop_assert!(m_key.ends_with("/manifest.json"));
        prop_assert!(s_key.starts_with(&prefix));
        prop_assert!(s_key.ends_with(".parquet"));
        prop_assert!(!MANIFEST_FORMAT.is_empty());
        prop_assert!(!MANIFEST_SUITE.is_empty());
    }

    /// `ReferenceSignal` canonical JSON and `outbox_key()` must remain deterministic
    /// across arbitrary namespaces, locators, and signal kinds.
    #[test]
    fn vfs_reference_signal_canonical_json_and_outbox_key(
        namespace in ident(1, 24),
        tenant_scope in ident(1, 24),
        locator in ident(1, 32),
        content_id in ident(1, 32),
        cause in ident(1, 32),
        generation in any::<u64>(),
        sequence in any::<u64>(),
        is_assert in any::<bool>(),
    ) {
        prop_assert_eq!(REFERENCE_FORMAT, "atlas.vfs-reference/v1");
        prop_assert!(MAX_CHUNK > 0);
        prop_assert!(MAX_RETRIES > 0);

        let kind = if is_assert { SignalKind::Assert } else { SignalKind::Release };
        prop_assert_eq!(kind.token(), if is_assert { "assert" } else { "release" });

        let epoch = EpochKey { generation, rank: 0, sequence };
        let sig = ReferenceSignal {
            namespace: namespace.clone(),
            tenant_scope: tenant_scope.clone(),
            epoch,
            locator: locator.clone(),
            content_id: content_id.clone(),
            kind,
            cause,
        };

        let (k_ns, k_ts, k_ep, k_loc, k_cid) = sig.outbox_key();
        prop_assert_eq!(k_ns, namespace.as_str());
        prop_assert_eq!(k_ts, tenant_scope.as_str());
        prop_assert_eq!(k_ep, epoch);
        prop_assert_eq!(k_loc, locator.as_str());
        prop_assert_eq!(k_cid, content_id.as_str());

        let c1 = sig.canonical();
        let c2 = sig.canonical();
        prop_assert_eq!(&c1, &c2);
        let parsed: serde_json::Value = serde_json::from_str(&c1).unwrap();
        prop_assert_eq!(parsed, sig.to_json());
    }

    /// `in_prefix_range` must match `str::starts_with`, `prefix_successor` must yield
    /// a strict exclusive upper bound, and reconciler defaults must stay positive.
    #[test]
    fn vfs_rows_prefix_range_and_reconciler_config_bounds(
        prefix in ".*",
        path in ".*",
    ) {
        prop_assert_eq!(in_prefix_range(&path, &prefix), path.starts_with(&prefix));
        if let Some(upper) = prefix_successor(&prefix) {
            prop_assert!(prefix < upper);
            prop_assert!(!in_prefix_range(&upper, &prefix));
        }

        let _table = PresentationTable::new();
        prop_assert!(!VFS_METADATA_VIEW_KEY.is_empty());
        prop_assert!(DEFAULT_SEAL_THRESHOLD > 0);
        prop_assert!(!RECONCILE_INTERVAL.is_zero());
        let cfg = ReconcileConfig::default();
        prop_assert_eq!(cfg.seal_threshold, DEFAULT_SEAL_THRESHOLD);
    }
}
