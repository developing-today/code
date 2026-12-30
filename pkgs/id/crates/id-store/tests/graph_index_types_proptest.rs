#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::graph_index` public types, constructors,
//! continuation wrappers, defaults, and error classes/formatting
//! (slice A-GRAPH-9125-02, #10234; Track C §1.4, #18437; #4405).

use std::collections::BTreeSet;

use id_store::graph_index::{
    AssertionKey, Continuation, FullIndexState, GraphFrontier, INDEX_SCHEMA, IndexBatch,
    IndexDurability, IndexError, IndexState, MAX_SUMMARY_BYTES, MAX_TYPE_TAG_BYTES,
    MAX_WILLOW_PATH_BYTES, Order, ROW_CEILING, RetractionEntry, RetractionFilter, ScanCost,
    ScanDirection, ScanOptions, ScanPage, SecondaryScanPage, WILLOW_VALUE_BYTES,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_assertion_key() -> impl Strategy<Value = AssertionKey> {
    (arb_bytes32(), any::<u32>()).prop_map(|(record, index)| AssertionKey { record, index })
}

fn arb_order() -> impl Strategy<Value = Order> {
    prop_oneof![Just(Order::Spo), Just(Order::Pos), Just(Order::Osp)]
}

#[test]
fn order_all_and_constants_satisfy_contract() {
    assert_eq!(INDEX_SCHEMA, 2);
    assert_eq!(ROW_CEILING, 1_000);
    assert_eq!(MAX_TYPE_TAG_BYTES, 4 * 1024);
    assert_eq!(MAX_SUMMARY_BYTES, 64 * 1024);
    assert_eq!(MAX_WILLOW_PATH_BYTES, 4 * 1024);
    assert_eq!(WILLOW_VALUE_BYTES, 72);

    assert_eq!(Order::ALL, [Order::Spo, Order::Pos, Order::Osp]);
    let names: BTreeSet<&str> = Order::ALL.iter().map(|o| o.name()).collect();
    assert_eq!(names.len(), 3);
    assert_eq!(Order::Spo.name(), "spo");
    assert_eq!(Order::Pos.name(), "pos");
    assert_eq!(Order::Osp.name(), "osp");
}

#[test]
fn default_types_start_empty_and_live_filtered() {
    let batch = IndexBatch::default();
    assert!(batch.triples.is_empty());
    assert!(batch.type_time.is_empty());
    assert!(batch.author_seq.is_empty());
    assert!(batch.willow_3d.is_empty());
    assert!(batch.retractions.is_empty());

    let state = IndexState::default();
    assert_eq!(state.count, 0);
    assert_eq!(state.digest, [0u8; 32]);

    let full = FullIndexState::default();
    assert_eq!(full.triples, state);
    assert_eq!(full.type_time, state);
    assert_eq!(full.author_seq, state);
    assert_eq!(full.willow_3d, state);
    assert_eq!(full.retractions, state);

    let frontier = GraphFrontier::default();
    assert_eq!(frontier.count, 0);
    assert_eq!(frontier.digest, [0u8; 32]);
    assert_eq!(frontier.graph_epoch, 0);

    assert_eq!(IndexDurability::default(), IndexDurability::Immediate);
    assert_eq!(ScanDirection::default(), ScanDirection::Asc);
    assert!(!ScanOptions::default().include_retracted);
    assert_eq!(ScanCost::default().scanned_rows, 0);
    assert_eq!(ScanCost::default().scanned_bytes, 0);
    assert_eq!(RetractionFilter::default(), RetractionFilter::All);
}

proptest! {
    #[test]
    fn retraction_entry_constructors_preserve_fields_and_index_mode(
        graph in arb_bytes32(),
        target in arb_assertion_key(),
        retraction_record in arb_bytes32(),
    ) {
        let single = RetractionEntry::assertion(graph, target, retraction_record);
        prop_assert_eq!(single.graph, graph);
        prop_assert_eq!(single.target_record, target.record);
        prop_assert_eq!(single.target_index, Some(target.index));
        prop_assert_eq!(single.retraction_record, retraction_record);

        let whole = RetractionEntry::whole_record(graph, target.record, retraction_record);
        prop_assert_eq!(whole.graph, graph);
        prop_assert_eq!(whole.target_record, target.record);
        prop_assert_eq!(whole.target_index, None);
        prop_assert_eq!(whole.retraction_record, retraction_record);
        prop_assert_ne!(single, whole);
    }

    #[test]
    fn continuation_round_trips_arbitrary_bytes(
        bytes in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let cont = Continuation::from_bytes(bytes.clone());
        prop_assert_eq!(cont.as_bytes(), bytes.as_slice());
    }

    #[test]
    fn scan_page_and_secondary_page_complete_iff_next_is_none(
        order in arb_order(),
        next_bytes in prop::option::of(prop::collection::vec(any::<u8>(), 0..=64)),
        scanned_rows in any::<u64>(),
        scanned_bytes in any::<u64>(),
    ) {
        let next = next_bytes.map(Continuation::from_bytes);
        let expect_complete = next.is_none();
        let cost = ScanCost {
            scanned_rows,
            scanned_bytes,
        };

        let primary = ScanPage {
            order,
            rows: Vec::new(),
            next: next.clone(),
            cost,
        };
        prop_assert_eq!(primary.complete(), expect_complete);

        let secondary: SecondaryScanPage<u64> = SecondaryScanPage {
            rows: Vec::new(),
            next,
            cost,
        };
        prop_assert_eq!(secondary.complete(), expect_complete);
    }

    #[test]
    fn index_error_classes_are_distinct_and_display_messages_include_parameters(
        storage_msg in "[a-z0-9 _:-]{0,32}",
        schema_ver in any::<u64>(),
        bad_limit in any::<usize>(),
        len in any::<usize>(),
        max in any::<usize>(),
    ) {
        let variants = [
            IndexError::Storage(storage_msg.clone()),
            IndexError::Unavailable("graph_spo"),
            IndexError::UnsupportedSchema(schema_ver),
            IndexError::Corrupt {
                table: "graph_pos",
                problem: "digest mismatch",
            },
            IndexError::CursorMismatch,
            IndexError::LimitOutOfRange(bad_limit),
            IndexError::InvalidRange,
            IndexError::ValueTooLarge {
                field: "type_tag",
                len,
                max,
            },
            IndexError::Conflict {
                table: "graph_type_time",
                problem: "value mismatch",
            },
        ];

        let classes: BTreeSet<&str> = variants.iter().map(IndexError::class).collect();
        prop_assert_eq!(classes.len(), variants.len());
        for err in &variants {
            prop_assert!(!err.class().is_empty());
            prop_assert!(!err.to_string().is_empty());
        }

        prop_assert!(variants[0].to_string().contains(&storage_msg));
        prop_assert!(variants[2].to_string().contains(&schema_ver.to_string()));
        prop_assert!(variants[5].to_string().contains(&bad_limit.to_string()));
        prop_assert!(variants[5].to_string().contains(&ROW_CEILING.to_string()));
        prop_assert!(variants[7].to_string().contains(&len.to_string()));
        prop_assert!(variants[7].to_string().contains(&max.to_string()));
    }
}
