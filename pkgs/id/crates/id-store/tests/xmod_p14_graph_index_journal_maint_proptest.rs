//! Phase 14 cross-module property-based integration tests for `graph_index`
//! and `graph_journal_maintenance` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::collections::BTreeSet;

use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::graph_index::{
    AssertionKey, FullIndexState, GraphFrontier, INDEX_SCHEMA, IndexBatch, IndexState,
    MAX_SUMMARY_BYTES, MAX_TYPE_TAG_BYTES, MAX_WILLOW_PATH_BYTES, Order, ROW_CEILING,
    WILLOW_VALUE_BYTES,
};
use id_store::graph_journal_maintenance::{
    JournalMaintenanceError, JournalPinReason, MAX_RETENTION_PIN_ID_BYTES,
};
use proptest::prelude::*;

const ALL_PIN_REASONS: [JournalPinReason; 5] = [
    JournalPinReason::ReplicaCursor,
    JournalPinReason::RollbackWindow,
    JournalPinReason::AuditHold,
    JournalPinReason::GcBarrier,
    JournalPinReason::OperatorHold,
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `graph_index` schema constants, `Order::ALL` names, `AssertionKey`
    /// ordering, and empty default state invariants must hold unconditionally.
    #[test]
    fn prop_graph_index_constants_order_and_assertion_key_ordering(
        rec_a in any::<[u8; 32]>(),
        idx_a in any::<u32>(),
        rec_b in any::<[u8; 32]>(),
        idx_b in any::<u32>(),
    ) {
        prop_assert_eq!(INDEX_SCHEMA, 2);
        prop_assert_eq!(ROW_CEILING, 1_000);
        prop_assert_eq!(MAX_TYPE_TAG_BYTES, 4 * 1024);
        prop_assert_eq!(MAX_SUMMARY_BYTES, 64 * 1024);
        prop_assert_eq!(MAX_WILLOW_PATH_BYTES, 4 * 1024);
        prop_assert_eq!(WILLOW_VALUE_BYTES, 72);

        let names: BTreeSet<&str> = Order::ALL.iter().map(|o| o.name()).collect();
        prop_assert_eq!(names.len(), 3);

        let ka = AssertionKey { record: rec_a, index: idx_a };
        let kb = AssertionKey { record: rec_b, index: idx_b };
        prop_assert_eq!(ka.cmp(&kb), (rec_a, idx_a).cmp(&(rec_b, idx_b)));
        prop_assert_eq!(ka == kb, rec_a == rec_b && idx_a == idx_b);

        let batch = IndexBatch::default();
        prop_assert!(batch.triples.is_empty());
        prop_assert!(batch.retractions.is_empty());
        let full = FullIndexState::default();
        prop_assert_eq!(full.triples, IndexState::default());
        let _frontier = GraphFrontier::default();
    }

    /// `JournalPinReason` wire tags must round-trip bijectively and reject
    /// padded, uppercased, or unknown tokens with `CorruptRecord`.
    #[test]
    fn prop_journal_pin_reason_wire_bijection_and_rejections(
        idx in 0usize..5usize,
        unknown in "[A-Za-z0-9 _-]{0,32}".prop_filter("not a valid pin reason", |s| {
            !matches!(
                s.as_str(),
                "replica_cursor" | "rollback_window" | "audit_hold" | "gc_barrier" | "operator_hold"
            )
        }),
        seed in any::<[u8; 32]>(),
    ) {
        prop_assert!(MAX_RETENTION_PIN_ID_BYTES > 0);
        let _env = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, seed));

        let reason = ALL_PIN_REASONS[idx];
        let wire = reason.as_str();
        prop_assert_eq!(JournalPinReason::parse(wire).unwrap(), reason);

        let padded = format!(" {wire} ");
        { let __pa = matches!(
            JournalPinReason::parse(&padded),
            Err(JournalMaintenanceError::CorruptRecord(_))
        ); prop_assert!(__pa); };
        let upper = wire.to_ascii_uppercase();
        { let __pa = matches!(
            JournalPinReason::parse(&upper),
            Err(JournalMaintenanceError::CorruptRecord(_))
        ); prop_assert!(__pa); };
        { let __pa = matches!(
            JournalPinReason::parse(&unknown),
            Err(JournalMaintenanceError::CorruptRecord(_))
        ); prop_assert!(__pa); };
    }
}
