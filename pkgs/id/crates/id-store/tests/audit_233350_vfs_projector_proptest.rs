//! Property-based audit suite for `id_store::vfs_projector`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime only exposes generic name `Gemini`)
//! - UTC timestamp: 2026-12-24T23:33:50Z
//! - Local timestamp: 2026-12-24T17:33:50-06:00 (America/Chicago)
//! - Target module: `pkgs/id/crates/id-store/src/vfs_projector.rs`
//!
//! Invariants covered:
//! 1. Folding any prefix of signed VFS records via `ScopeState::fold_with_diff`
//!    and applying the resulting `RowChange`s keeps `MaterializedRows` equal to
//!    `ScopeState::rows()`, while re-folding returns `Fold::AlreadyFolded` with
//!    an empty diff.
//! 2. `MaterializedRows::apply` rejects drifted duplicate inserts and absent
//!    removals atomically (`false` with zero mutation).
//! 3. `ReferenceSignal::canonical()` produces valid deterministic JSON carrying
//!    `REFERENCE_FORMAT` and `kind.token()`, matching `outbox_key()`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use id_core::hash_profile::ProfileDispatch;
use id_store::vfs_manifest::EpochKey;
use id_store::vfs_projector::{
    Fold, MaterializedRows, REFERENCE_FORMAT, ReferenceSignal, RowChange, ScopeState, SignalKind,
};
use proptest::prelude::*;
use serde_json::Value as Json;
use vfs_fixture::{GENESIS, NAMESPACE, Producer, TENANT, vectors};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn fold_with_diff_keeps_materialized_rows_equal_to_full_projection(
        prefix_len in 1usize..=6,
    ) {
        let records = vectors(&GENESIS);
        let take = prefix_len.min(records.len());
        let dispatch = ProfileDispatch::default();

        let mut state = ScopeState::new(NAMESPACE, TENANT).unwrap();
        let mut materialized = MaterializedRows::new();
        prop_assert!(materialized.is_empty());

        // The current fold API consumes signed snapshot records; snapshot
        // k asserts the first k genesis locations, so folding the sequence
        // accumulates rows exactly as per-record folds did.
        let mut producer = Producer::new();
        for k in 1..=take {
            let record = producer.snapshot(&records[..k]);
            let (fold, diff) = state.fold_with_diff(&record, &dispatch).unwrap();
            prop_assert!(matches!(fold, Fold::Applied { .. }), "expected Fold::Applied");
            prop_assert!(materialized.apply(&diff));
            prop_assert_eq!(materialized.rows(), state.rows());
            prop_assert_eq!(materialized.len(), state.rows().len());

            let (replay_fold, replay_diff) = state.fold_with_diff(&record, &dispatch).unwrap();
            prop_assert_eq!(replay_fold, Fold::AlreadyFolded);
            prop_assert!(replay_diff.is_empty());
        }

        if let Some(first_row) = materialized.rows().first().cloned() {
            let before_drift = materialized.clone();
            prop_assert!(!materialized.apply(&[RowChange::Inserted(first_row.clone())]));
            prop_assert_eq!(&materialized, &before_drift);

            let mut empty = MaterializedRows::new();
            prop_assert!(!empty.apply(&[RowChange::Removed(first_row)]));
            prop_assert!(empty.is_empty());
        }
    }

    #[test]
    fn reference_signal_canonical_json_and_outbox_key_invariants(
        namespace in "[a-z][a-z0-9-]{1,10}",
        tenant_scope in "[a-z][a-z0-9-]{1,10}",
        locator in "path:[a-z0-9/]{1,16}",
        content_id in "b3:[a-f0-9]{8,16}",
        cause in "env:[a-f0-9]{8,16}",
        generation in 0u64..=1_000,
        seq in 0u64..=100,
        is_tombstone in any::<bool>(),
        is_assert in any::<bool>(),
    ) {
        let epoch = if is_tombstone {
            EpochKey::tombstone(generation, seq)
        } else {
            EpochKey::snapshot(generation)
        };
        let kind = if is_assert {
            SignalKind::Assert
        } else {
            SignalKind::Release
        };

        let signal = ReferenceSignal {
            namespace: namespace.clone(),
            tenant_scope: tenant_scope.clone(),
            epoch,
            locator: locator.clone(),
            content_id: content_id.clone(),
            kind,
            cause: cause.clone(),
        };

        prop_assert_eq!(
            signal.outbox_key(),
            (
                namespace.as_str(),
                tenant_scope.as_str(),
                epoch,
                locator.as_str(),
                content_id.as_str(),
            )
        );

        let canonical_a = signal.canonical();
        let canonical_b = signal.canonical();
        prop_assert_eq!(&canonical_a, &canonical_b);

        let parsed: Json = serde_json::from_str(&canonical_a).unwrap();
        prop_assert_eq!(parsed["format"].as_str(), Some(REFERENCE_FORMAT));
        prop_assert_eq!(parsed["kind"].as_str(), Some(kind.token()));
        prop_assert_eq!(parsed["namespace"].as_str(), Some(namespace.as_str()));
        prop_assert_eq!(parsed["tenant_scope"].as_str(), Some(tenant_scope.as_str()));
        prop_assert_eq!(parsed["cause"].as_str(), Some(cause.as_str()));
    }
}
