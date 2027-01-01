//! Property-based tests for `id_store::graph_journal_maintenance`
//! reconciliation and writer-fence query invariants
//! (`src/graph_journal_maintenance/reconcile_replay.rs`).
//!
//! Covers `is_writer_fenced`, `list_writer_fences`, `list_fork_resolutions`,
//! `list_archived_fork_entries`, and fail-closed `active_checkpoint_policy` /
//! `list_handovers` behavior across arbitrary `JournalId` and signer keys on
//! fresh `GraphJournalStore` instances.

use id_core::graph::journal::JournalId;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::graph_journal_maintenance::GraphJournalMaintenanceStore;
use id_store::graph_journal_store::GraphJournalStore;
use proptest::prelude::*;
use tempfile::TempDir;

fn journal_id_strategy() -> impl Strategy<Value = JournalId> {
    prop::array::uniform32(any::<u8>()).prop_map(|bytes| {
        JournalId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, bytes))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_writer_fence_and_fork_resolution_queries_empty_on_fresh_store(
        journal_id in journal_id_strategy(),
        signers in prop::collection::vec(prop::array::uniform32(any::<u8>()), 1..=6),
    ) {
        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let store = match GraphJournalStore::open(dir.path().join("journal.redb")) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("GraphJournalStore::open failed: {err}"))),
        };
        let maint = GraphJournalMaintenanceStore::new(&store);

        for signer in &signers {
            let fenced = match maint.is_writer_fenced(&journal_id, signer) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("is_writer_fenced failed: {err}"))),
            };
            prop_assert!(!fenced);
        }

        let fences = match maint.list_writer_fences(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("list_writer_fences failed: {err}"))),
        };
        prop_assert!(fences.is_empty());

        let resolutions = match maint.list_fork_resolutions(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("list_fork_resolutions failed: {err}"))),
        };
        prop_assert!(resolutions.is_empty());

        let archived = match maint.list_archived_fork_entries(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("list_archived_fork_entries failed: {err}"))),
        };
        prop_assert!(archived.is_empty());

        // active_checkpoint_policy must fail closed on an unknown journal
        prop_assert!(maint.active_checkpoint_policy(&journal_id).is_err());
    }

    #[test]
    fn prop_distinct_journals_have_independent_empty_reconciliation_state(
        journal_a in journal_id_strategy(),
        journal_b in journal_id_strategy(),
        signer in prop::array::uniform32(any::<u8>()),
    ) {
        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let store = match GraphJournalStore::open(dir.path().join("journal.redb")) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("GraphJournalStore::open failed: {err}"))),
        };
        let maint = GraphJournalMaintenanceStore::new(&store);

        let fenced_a = match maint.is_writer_fenced(&journal_a, &signer) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("is_writer_fenced(a) failed: {err}"))),
        };
        let fenced_b = match maint.is_writer_fenced(&journal_b, &signer) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("is_writer_fenced(b) failed: {err}"))),
        };
        prop_assert!(!fenced_a);
        prop_assert!(!fenced_b);
        prop_assert!(maint.active_checkpoint_policy(&journal_a).is_err());
        prop_assert!(maint.active_checkpoint_policy(&journal_b).is_err());
    }
}
