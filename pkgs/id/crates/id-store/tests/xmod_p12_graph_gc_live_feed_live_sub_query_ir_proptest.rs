//! Phase 12 Part 1 cross-module property-based tests for `graph_gc`,
//! `graph_live_feed`, `graph_live_sub`, and `graph_query_ir`.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::live_sub::Row;
use id_store::graph_gc::{
    GcError, KeepReason, PHYSICAL_DELETION_ENABLED, PlanAction, ReferenceIndex, RetentionPolicy,
};
use id_store::graph_live_feed::LiveFeedError;
use id_store::graph_live_sub::{BridgeError, decode_row_triple};
use id_store::graph_query_ir::{
    DEFAULT_MAX_INTERMEDIATE_ROWS, HARD_MAX_INTERMEDIATE_ROWS, QueryError,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn graph_gc_fenced_planner_and_stale_fence_invalidation(
        obj in any::<[u8; 32]>(),
        ref_id in any::<[u8; 32]>(),
        size_bytes in 1u64..100_000,
        t0 in 1u64..1_000,
        retain_delta in 1u64..500,
        age_ticks in 1u64..200,
    ) {
        prop_assert!(!PHYSICAL_DELETION_ENABLED);
        let mut idx = ReferenceIndex::new();
        let gen1 = idx.add_reference(obj, ref_id, size_bytes, t0);
        prop_assert_eq!(gen1, 1);
        prop_assert!(idx.contains(&obj));
        prop_assert!(idx.is_referenced(&obj));

        // Cannot tombstone while referenced.
        prop_assert_eq!(idx.tombstone(&obj, t0), Err(GcError::StillReferenced(obj)));

        // Pin retention beyond t0, remove reference, and tombstone.
        let retain_until = t0 + retain_delta;
        prop_assert!(idx.retain_until(&obj, retain_until));
        prop_assert!(idx.remove_reference(&obj, &ref_id));
        prop_assert!(!idx.is_referenced(&obj));
        let fence = idx.tombstone(&obj, t0).unwrap();
        prop_assert_eq!(fence, idx.fence());

        // While retention pin is active, planner keeps object RetainedByPolicy.
        let policy = RetentionPolicy::new(0, age_ticks);
        let plan_retained = idx.plan(&policy, t0);
        prop_assert_eq!(plan_retained.entries.len(), 1);
        prop_assert_eq!(
            plan_retained.entries[0].action,
            PlanAction::Keep(KeepReason::RetainedByPolicy)
        );

        // After both retention pin and tombstone age elapse, planner marks Collect.
        let collect_tick = retain_until.max(t0 + age_ticks);
        let plan_collect = idx.plan(&policy, collect_tick);
        prop_assert_eq!(plan_collect.entries[0].action, PlanAction::Collect);

        // Fresh execute sees current fence and refuses because physical deletion is disabled.
        prop_assert_eq!(
            idx.execute(&plan_collect),
            Err(GcError::PhysicalDeletionDisabled)
        );

        // Adding a new reference advances generation and invalidates the old plan's fence.
        idx.add_reference(obj, ref_id, size_bytes, collect_tick + 1);
        { let __pa = matches!(
            idx.execute(&plan_collect),
            Err(GcError::StaleFence { .. })
        ); prop_assert!(__pa); };
    }

    #[test]
    fn graph_live_sub_decode_row_triple_rejects_corrupt_bytes_and_preserves_constants(
        garbage in prop::collection::vec(any::<u8>(), 0..24),
        scanned in any::<u64>(),
        rows in any::<u64>(),
        limit in any::<u64>(),
    ) {
        prop_assert!(DEFAULT_MAX_INTERMEDIATE_ROWS <= HARD_MAX_INTERMEDIATE_ROWS);

        let row = Row {
            key: garbage,
            value: Vec::new(),
            support: Vec::new(),
        };
        // Arbitrary short byte slices either fail postcard decoding with CorruptRow or decode to a valid 4-tuple.
        if let Err(err) = decode_row_triple(&row) {
            { let __pa = matches!(err, BridgeError::CorruptRow); prop_assert!(__pa); };
        }

        // Stable machine-readable error classes across QueryError and LiveFeedError.
        prop_assert_eq!(QueryError::UnauthorizedGraph.class(), "unauthorized_graph");
        prop_assert_eq!(QueryError::CursorExpired.class(), "cursor_expired");
        prop_assert_eq!(QueryError::CursorMismatch.class(), "cursor_mismatch");
        prop_assert_eq!(QueryError::BudgetExceeded { scanned }.class(), "budget_exceeded");
        prop_assert_eq!(
            QueryError::IntermediateRowsExceeded { rows, limit }.class(),
            "intermediate_rows_exceeded"
        );
        prop_assert_eq!(LiveFeedError::InvalidTermEncoding.class(), "invalid_term_encoding");
        prop_assert_eq!(LiveFeedError::StaleMask.class(), "stale_mask");
    }
}
