//! Property-based tests for `id_store::blob_migration` state and error types.
//!
//! Validates `MigrationState` wire-tag bijection (`as_str` <-> `from_str_tag`),
//! strict rejection of unknown or differently-cased wire tags, deterministic
//! `Ord`/`Hash` invariants, `UnpinSourceOutcome` value semantics, and
//! `BlobMigrationStoreError` display formatting.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeSet, HashSet};

use id_store::blob_migration::{
    BlobMigrationStoreError, MAX_ABORT_REASON_BYTES, MigrationState, UnpinSourceOutcome,
};
use proptest::prelude::*;

const ALL_STATES: [MigrationState; 5] = [
    MigrationState::Planned,
    MigrationState::Staged,
    MigrationState::Committed,
    MigrationState::SourceUnpinned,
    MigrationState::Aborted,
];

proptest! {
    #[test]
    fn prop_migration_state_wire_tag_bijection_and_rejection(
        idx in 0usize..5usize,
        unknown in "[A-Za-z0-9_-]{0,32}".prop_filter("not a canonical wire tag", |s| {
            !matches!(
                s.as_str(),
                "planned" | "staged" | "committed" | "source_unpinned" | "aborted"
            )
        })
    ) {
        let state = ALL_STATES[idx];
        let tag = state.as_str();
        prop_assert_eq!(MigrationState::from_str_tag(tag), Some(state));
        prop_assert_eq!(MigrationState::from_str_tag(&unknown), None);

        // Wire tags are strictly lowercase ASCII; uppercasing must be rejected.
        let upper = tag.to_ascii_uppercase();
        prop_assert_eq!(MigrationState::from_str_tag(&upper), None);
    }

    #[test]
    fn prop_blob_migration_store_error_display_preserves_detail(
        msg in "[ -~]{1,64}"
    ) {
        let storage = BlobMigrationStoreError::Storage(msg.clone());
        prop_assert!(storage.to_string().contains(&msg));

        let corrupt = BlobMigrationStoreError::CorruptRecord { detail: msg.clone() };
        prop_assert!(corrupt.to_string().contains(&msg));

        let invalid = BlobMigrationStoreError::InvalidAbortReason;
        prop_assert!(invalid.to_string().contains("256"));
    }
}

#[test]
fn migration_state_variants_are_distinct_and_ordered() {
    assert_eq!(MAX_ABORT_REASON_BYTES, 256);
    let ordered: BTreeSet<MigrationState> = ALL_STATES.into_iter().collect();
    let hashed: HashSet<MigrationState> = ALL_STATES.into_iter().collect();
    let tags: HashSet<&str> = ALL_STATES.into_iter().map(MigrationState::as_str).collect();
    assert_eq!(ordered.len(), ALL_STATES.len());
    assert_eq!(hashed.len(), ALL_STATES.len());
    assert_eq!(tags.len(), ALL_STATES.len());
    assert_ne!(
        UnpinSourceOutcome::Unpinned,
        UnpinSourceOutcome::AlreadyUnpinned
    );
}
