//! Integration contract tests for `id_store::graph_gc` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::graph_gc::{
    GcError, KeepReason, PHYSICAL_DELETION_ENABLED, PlanAction, ReferenceIndex, RetentionPolicy,
};

#[test]
fn referenced_and_retained_objects_resist_collection() {
    assert!(!PHYSICAL_DELETION_ENABLED);

    let mut idx = ReferenceIndex::new();
    assert_eq!(idx.object_count(), 0);

    let obj = [1u8; 32];
    let r1 = [10u8; 32];
    idx.add_reference(obj, r1, 100, 0);
    assert!(idx.contains(&obj));
    assert!(idx.is_referenced(&obj));
    assert_eq!(idx.object_count(), 1);

    let policy = RetentionPolicy::new(0, 0);
    let plan = idx.plan(&policy, 500);
    assert!(plan.collectable().is_empty());
    assert_eq!(
        plan.entries[0].action,
        PlanAction::Keep(KeepReason::Referenced)
    );

    // Removing the only reference and applying a retention hold keeps the object until expiry.
    assert!(idx.remove_reference(&obj, &r1));
    assert!(!idx.is_referenced(&obj));
    assert!(idx.retain_until(&obj, 1_000));
    idx.tombstone(&obj, 100).unwrap();

    let held_plan = idx.plan(&policy, 500);
    assert!(held_plan.collectable().is_empty());

    let collect_plan = idx.plan(&policy, 1_500);
    assert_eq!(collect_plan.collectable(), vec![obj]);

    // Advancing the generation invalidates the earlier plan's fence.
    idx.add_reference([2u8; 32], [20u8; 32], 1_501, 0);
    assert!(matches!(
        idx.execute(&collect_plan).unwrap_err(),
        GcError::StaleFence { .. }
    ));
}
