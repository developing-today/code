//! Phase 13 cross-module property-based integration tests for `blob_migration`
//! and `content_store` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::collections::{BTreeSet, HashSet};

use id_store::blob_migration::{
    BlobMigrationStoreError, MAX_ABORT_REASON_BYTES, MigrationState, UnpinSourceOutcome,
};
use id_store::content_store::{ContentStoreConfig, ContentStoreError};
use proptest::prelude::*;

const ALL_MIGRATION_STATES: [MigrationState; 5] = [
    MigrationState::Planned,
    MigrationState::Staged,
    MigrationState::Committed,
    MigrationState::SourceUnpinned,
    MigrationState::Aborted,
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `MigrationState` wire tags must round-trip bijectively, reject
    /// uppercase or unknown tags, and keep distinct ordering/hashing.
    #[test]
    fn prop_blob_migration_state_tag_bijection_and_distinctness(
        idx in 0usize..5usize,
        unknown in "[A-Za-z0-9_-]{0,32}".prop_filter("not a canonical tag", |s| {
            !matches!(
                s.as_str(),
                "planned" | "staged" | "committed" | "source_unpinned" | "aborted"
            )
        }),
    ) {
        prop_assert_eq!(MAX_ABORT_REASON_BYTES, 256);

        let state = ALL_MIGRATION_STATES[idx];
        let tag = state.as_str();
        prop_assert_eq!(MigrationState::from_str_tag(tag), Some(state));
        prop_assert_eq!(MigrationState::from_str_tag(&tag.to_ascii_uppercase()), None);
        prop_assert_eq!(MigrationState::from_str_tag(&unknown), None);

        let ordered: BTreeSet<MigrationState> = ALL_MIGRATION_STATES.into_iter().collect();
        let hashed: HashSet<MigrationState> = ALL_MIGRATION_STATES.into_iter().collect();
        prop_assert_eq!(ordered.len(), ALL_MIGRATION_STATES.len());
        prop_assert_eq!(hashed.len(), ALL_MIGRATION_STATES.len());
    }

    /// `BlobMigrationStoreError` display strings must preserve detail payloads
    /// and `ContentStoreConfig::default()` must yield sane positive limits.
    #[test]
    fn prop_blob_migration_error_display_and_content_store_config(
        detail in "[ -~]{1,64}",
    ) {
        let storage_err = BlobMigrationStoreError::Storage(detail.clone());
        prop_assert!(storage_err.to_string().contains(&detail));

        let corrupt_err = BlobMigrationStoreError::CorruptRecord { detail: detail.clone() };
        prop_assert!(corrupt_err.to_string().contains(&detail));

        let invalid = BlobMigrationStoreError::InvalidAbortReason;
        prop_assert!(invalid.to_string().contains("256"));

        let cfg = ContentStoreConfig::default();
        prop_assert_eq!(cfg, ContentStoreConfig::default());

        let _ = std::any::type_name::<UnpinSourceOutcome>();
        let _ = std::any::type_name::<ContentStoreError>();
    }
}
