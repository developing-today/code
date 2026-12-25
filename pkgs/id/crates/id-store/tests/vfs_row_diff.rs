//! Row diffs from the VFS projector (IDEA-0540, #22863): a view kept
//! current by applying each fold's `RowChange`s equals a full
//! re-projection after every record.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod vfs_fixture;

use id_core::hash_profile::ProfileDispatch;
use proptest::prelude::*;

use id_store::location_index::TombstoneKind;
use id_store::vfs_projector::{Fold, FoldRecord, MaterializedRows, RowChange, ScopeState};

use vfs_fixture::{GENESIS, NAMESPACE, Producer, TENANT, located, vectors};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

fn fold(
    state: &mut ScopeState,
    view: &mut MaterializedRows,
    record: &FoldRecord,
) -> Vec<RowChange> {
    let (_, changes) = state.fold_with_diff(record, &dispatch()).unwrap();
    assert!(view.apply(&changes), "diff did not fit the view");
    assert_eq!(view.rows(), state.rows(), "view drifted from the scope");
    changes
}

#[test]
fn genesis_inserts_every_row() {
    let mut state = ScopeState::new(NAMESPACE, TENANT).unwrap();
    let mut view = MaterializedRows::new();
    let mut producer = Producer::new();
    let record = producer.snapshot(&vectors(&GENESIS));
    let changes = fold(&mut state, &mut view, &record);
    assert!(!changes.is_empty());
    assert!(
        changes
            .iter()
            .all(|change| matches!(change, RowChange::Inserted(_)))
    );
    assert_eq!(changes.len(), state.rows().len());
}

#[test]
fn reasserting_unchanged_locations_changes_only_lineage() {
    let mut state = ScopeState::new(NAMESPACE, TENANT).unwrap();
    let mut view = MaterializedRows::new();
    let mut producer = Producer::new();
    let first = producer.snapshot(&[located(0, 0, 10, true)]);
    fold(&mut state, &mut view, &first);
    // A second snapshot re-asserts the same location from a newer
    // snapshot, so its row's lineage changes and nothing else is touched.
    let second = producer.snapshot(&[located(0, 0, 10, true)]);
    let changes = fold(&mut state, &mut view, &second);
    assert_eq!(changes.len(), 1);
    assert!(matches!(changes[0], RowChange::Updated { .. }));
}

#[test]
fn tombstone_updates_only_its_target() {
    let mut state = ScopeState::new(NAMESPACE, TENANT).unwrap();
    let mut view = MaterializedRows::new();
    let mut producer = Producer::new();
    let a = located(0, 0, 10, true);
    let b = located(1, 1, 11, true);
    fold(&mut state, &mut view, &producer.snapshot(&[a.clone(), b]));
    let record = producer.tombstone(TombstoneKind::Delete, &a);
    let changes = fold(&mut state, &mut view, &record);
    assert_eq!(changes.len(), 1);
    let RowChange::Updated { before, after } = &changes[0] else {
        panic!("expected an update, got {changes:?}");
    };
    assert_eq!(before.primary_key(), after.primary_key());
    assert_ne!(before.state, after.state);
}

#[test]
fn already_folded_record_changes_nothing() {
    let mut state = ScopeState::new(NAMESPACE, TENANT).unwrap();
    let mut view = MaterializedRows::new();
    let mut producer = Producer::new();
    let record = producer.snapshot(&[located(2, 1, 5, false)]);
    fold(&mut state, &mut view, &record);
    let (outcome, changes) = state.fold_with_diff(&record, &dispatch()).unwrap();
    assert_eq!(outcome, Fold::AlreadyFolded);
    assert!(changes.is_empty());
}

#[test]
fn drifted_view_refuses_a_diff() {
    let mut state = ScopeState::new(NAMESPACE, TENANT).unwrap();
    let mut producer = Producer::new();
    let a = located(0, 0, 10, true);
    let (_, inserted) = state
        .fold_with_diff(&producer.snapshot(std::slice::from_ref(&a)), &dispatch())
        .unwrap();
    let (_, updated) = state
        .fold_with_diff(&producer.tombstone(TombstoneKind::Delete, &a), &dispatch())
        .unwrap();
    // A view that never saw the insert cannot take the update.
    let mut drifted = MaterializedRows::new();
    assert!(!drifted.apply(&updated));
    assert!(drifted.is_empty());
    // Seeded from the full projection, it matches the scope again.
    let mut seeded = MaterializedRows::from_rows(state.rows());
    assert_eq!(seeded.rows(), state.rows());
    // Re-applying an insert over an existing row is refused too.
    assert!(!seeded.apply(&inserted));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn diffs_track_full_projection(
        steps in prop::collection::vec(
            (any::<bool>(), 0usize..10, 0usize..3, 0u64..50, any::<bool>()),
            1..12,
        )
    ) {
        let mut state = ScopeState::new(NAMESPACE, TENANT).unwrap();
        let mut view = MaterializedRows::new();
        let mut producer = Producer::new();
        let mut asserted = Vec::new();
        for (tombstone, slot, class, observed_at, with_object) in steps {
            let record = if tombstone && !asserted.is_empty() {
                let target = &asserted[slot % asserted.len()];
                producer.tombstone(TombstoneKind::Delete, target)
            } else {
                let item = located(slot, class, observed_at, with_object);
                asserted.push(item.clone());
                producer.snapshot(&[item])
            };
            let (_, changes) = state.fold_with_diff(&record, &dispatch()).unwrap();
            prop_assert!(view.apply(&changes));
            prop_assert_eq!(view.rows(), state.rows());
        }
    }
}
