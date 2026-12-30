//! Additive property-based audit tests for `id_store::vfs_reconciler`.
//!
//! Validates reconciler vocabulary, configuration defaults, error formatting,
//! and end-to-end `reconcile` invariants on empty and garbage-populated buckets:
//! - `RECONCILE_INTERVAL`, `DEFAULT_SEAL_THRESHOLD`, and `ReconcileConfig::default`
//! - `reconcile` no-op and zero-write guarantees on empty buckets (including `seal_threshold = 0`)
//! - Panic-free ignoring of undecodable objects under snapshot and tombstone prefixes
//! - Idempotence across repeated reconcile passes
//! - `ReconcileError`, `BehindCursor`, `AuditOutcome`, and `ReconcileReport` invariants

use std::collections::BTreeMap;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_store::vfs_manifest::{EpochKey, Layout};
use id_store::vfs_projector::{MemoryStore, ScopeStore};
use id_store::vfs_reconciler::{
    AuditOutcome, BehindCursor, DEFAULT_SEAL_THRESHOLD, RECONCILE_INTERVAL, ReconcileConfig,
    ReconcileError, ReconcileReport, reconcile,
};
use proptest::prelude::*;

fn safe_label() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,20}"
}

fn arb_signing_key() -> impl Strategy<Value = SigningKey> {
    proptest::array::uniform32(any::<u8>()).prop_map(|bytes| SigningKey::from_bytes(&bytes))
}

proptest! {
    #[test]
    fn reconcile_config_and_constants_invariants(threshold in any::<usize>()) {
        prop_assert_eq!(RECONCILE_INTERVAL, Duration::from_secs(5 * 60));
        prop_assert_eq!(DEFAULT_SEAL_THRESHOLD, 1_000);

        let default_cfg = ReconcileConfig::default();
        prop_assert_eq!(default_cfg.seal_threshold, DEFAULT_SEAL_THRESHOLD);

        let custom = ReconcileConfig {
            seal_threshold: threshold,
        };
        prop_assert_eq!(custom.seal_threshold, threshold);
        prop_assert_eq!(custom, ReconcileConfig { seal_threshold: threshold });
        // Hoisted out of prop_assert!: format capture cannot expand
        // inside the macro. Debug derive: vfs_reconciler.rs:65-66.
        let custom_debug = format!("{custom:?}");
        prop_assert!(!custom_debug.is_empty());
    }

    #[test]
    fn reconcile_empty_bucket_is_noop_and_writes_nothing(
        namespace in safe_label(),
        tenant_scope in safe_label(),
        seal_threshold in prop_oneof![Just(0usize), Just(1usize), 2usize..=2_000usize],
        signer in safe_label(),
        key in arb_signing_key(),
    ) {
        let mut store = MemoryStore::new();
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let dispatch = ProfileDispatch::default();
        let config = ReconcileConfig { seal_threshold };

        let Ok(report) = reconcile(
            &mut store,
            &mut bucket,
            &namespace,
            &tenant_scope,
            config,
            &dispatch,
            &signer,
            &key,
        ) else {
            prop_assert!(false, "reconcile on empty bucket must succeed");
            return Ok(());
        };

        prop_assert_eq!(
            report,
            ReconcileReport {
                snapshots_folded: 0,
                tombstones_folded: 0,
                signals: 0,
                behind_cursor: Vec::new(),
                sealed: None,
                audit: AuditOutcome::NoSealedManifest,
            }
        );
        prop_assert!(store.load().is_none());
        prop_assert!(bucket.is_empty());
    }

    #[test]
    fn reconcile_ignores_undecodable_garbage_objects_without_panicking(
        namespace in safe_label(),
        tenant_scope in safe_label(),
        snap_suffix in safe_label(),
        tomb_suffix in safe_label(),
        snap_garbage in proptest::collection::vec(any::<u8>(), 0..=64),
        tomb_garbage in proptest::collection::vec(any::<u8>(), 0..=64),
        signer in safe_label(),
        key in arb_signing_key(),
    ) {
        let layout = Layout::new(&namespace, &tenant_scope);
        let mut store = MemoryStore::new();
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        bucket.insert(format!("{}{snap_suffix}.cbor", layout.snapshots_prefix()), snap_garbage);
        bucket.insert(format!("{}{tomb_suffix}.cbor", layout.tombstones_prefix()), tomb_garbage);
        let before_len = bucket.len();

        let dispatch = ProfileDispatch::default();
        let Ok(report) = reconcile(
            &mut store,
            &mut bucket,
            &namespace,
            &tenant_scope,
            ReconcileConfig::default(),
            &dispatch,
            &signer,
            &key,
        ) else {
            prop_assert!(false, "reconcile must ignore undecodable objects without error");
            return Ok(());
        };

        prop_assert_eq!(report.snapshots_folded, 0);
        prop_assert_eq!(report.tombstones_folded, 0);
        prop_assert_eq!(report.signals, 0);
        prop_assert!(report.behind_cursor.is_empty());
        prop_assert_eq!(report.sealed, None);
        prop_assert_eq!(report.audit, AuditOutcome::NoSealedManifest);
        prop_assert!(store.load().is_none());
        prop_assert_eq!(bucket.len(), before_len);
    }

    #[test]
    fn reconcile_is_idempotent_on_repeated_empty_passes(
        namespace in safe_label(),
        tenant_scope in safe_label(),
        signer in safe_label(),
        key in arb_signing_key(),
    ) {
        let mut store = MemoryStore::new();
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let dispatch = ProfileDispatch::default();

        let Ok(first) = reconcile(
            &mut store,
            &mut bucket,
            &namespace,
            &tenant_scope,
            ReconcileConfig::default(),
            &dispatch,
            &signer,
            &key,
        ) else {
            prop_assert!(false, "first empty reconcile must succeed");
            return Ok(());
        };
        let Ok(second) = reconcile(
            &mut store,
            &mut bucket,
            &namespace,
            &tenant_scope,
            ReconcileConfig::default(),
            &dispatch,
            &signer,
            &key,
        ) else {
            prop_assert!(false, "second empty reconcile must succeed");
            return Ok(());
        };

        prop_assert_eq!(first, second);
        prop_assert!(store.load().is_none());
        prop_assert!(bucket.is_empty());
    }

    #[test]
    fn reconcile_error_display_and_debug_invariants(head_generation in any::<u64>()) {
        let err = ReconcileError::BrokenChain { head_generation };
        let rendered = err.to_string();
        prop_assert!(rendered.contains(&head_generation.to_string()));
        // Hoisted out of prop_assert!: format capture cannot expand
        // inside the macro. Debug derive: vfs_reconciler.rs:125-126.
        let err_debug = format!("{err:?}");
        prop_assert!(!err_debug.is_empty());
        prop_assert_eq!(err.clone(), ReconcileError::BrokenChain { head_generation });
        let err_ref: &dyn std::error::Error = &err;
        prop_assert_eq!(err_ref.to_string(), rendered);
    }

    #[test]
    fn behind_cursor_and_audit_outcome_value_invariants(
        id in safe_label(),
        generation in any::<u64>(),
        detail in any::<String>(),
    ) {
        let order = EpochKey::snapshot(generation);
        let bc = BehindCursor {
            id: id.clone(),
            order,
        };
        prop_assert_eq!(bc.id.as_str(), id.as_str());
        prop_assert_eq!(bc.order, order);
        prop_assert_eq!(bc.clone(), BehindCursor { id, order });

        let div = AuditOutcome::Divergence { detail: detail.clone() };
        prop_assert_ne!(AuditOutcome::NoSealedManifest, AuditOutcome::Match);
        prop_assert_ne!(AuditOutcome::Match, div.clone());
        prop_assert_ne!(AuditOutcome::NoSealedManifest, div.clone());
        prop_assert_eq!(div, AuditOutcome::Divergence { detail });
    }
}
