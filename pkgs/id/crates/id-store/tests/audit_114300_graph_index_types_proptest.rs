//! Property-based audit tests for `id_store::graph_index::types`
//! (`Order`, `AssertionKey`, `RetractionEntry`, `ScanPage`, `SecondaryScanPage`,
//! `Continuation`, `IndexError`, and schema/cap constants).

use id_store::graph_index::{
    AssertionKey, Continuation, INDEX_SCHEMA, IndexError, MAX_SUMMARY_BYTES, MAX_TYPE_TAG_BYTES,
    MAX_WILLOW_PATH_BYTES, Order, ROW_CEILING, RetractionEntry, ScanCost, ScanPage,
    SecondaryScanPage, WILLOW_VALUE_BYTES,
};
use proptest::prelude::*;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

proptest! {
    #![proptest_config(proptest_cfg(32))]

    #[test]
    fn prop_order_all_names_and_ordering_invariants(idx in 0_usize..3) {
        let ord = Order::ALL[idx];
        let expected_name = match ord {
            Order::Spo => "spo",
            Order::Pos => "pos",
            Order::Osp => "osp",
        };
        prop_assert_eq!(ord.name(), expected_name);
        prop_assert!(Order::Spo < Order::Pos);
        prop_assert!(Order::Pos < Order::Osp);
    }

    #[test]
    fn prop_retraction_entry_assertion_vs_whole_record_invariants(
        graph in any::<[u8; 32]>(),
        target_record in any::<[u8; 32]>(),
        index in any::<u32>(),
        retraction_record in any::<[u8; 32]>(),
    ) {
        let key = AssertionKey {
            record: target_record,
            index,
        };
        let single = RetractionEntry::assertion(graph, key, retraction_record);
        let whole = RetractionEntry::whole_record(graph, target_record, retraction_record);

        prop_assert_eq!(single.graph, graph);
        prop_assert_eq!(single.target_record, target_record);
        prop_assert_eq!(single.target_index, Some(index));
        prop_assert_eq!(single.retraction_record, retraction_record);

        prop_assert_eq!(whole.graph, graph);
        prop_assert_eq!(whole.target_record, target_record);
        prop_assert_eq!(whole.target_index, None);
        prop_assert_eq!(whole.retraction_record, retraction_record);

        prop_assert_ne!(single, whole);
        prop_assert!(whole < single);
    }

    #[test]
    fn prop_scan_pages_complete_and_continuation_bytes_roundtrip(
        cursor_bytes in prop::option::of(proptest::collection::vec(any::<u8>(), 0..=128)),
        order_idx in 0_usize..3,
    ) {
        let next = cursor_bytes.as_ref().map(|b| {
            let c = Continuation::from_bytes(b.clone());
            c
        });
        if let (Some(raw), Some(cont)) = (&cursor_bytes, &next) {
            prop_assert_eq!(cont.as_bytes(), raw.as_slice());
        }

        let primary = ScanPage {
            order: Order::ALL[order_idx],
            rows: Vec::new(),
            next: next.clone(),
            cost: ScanCost::default(),
        };
        prop_assert_eq!(primary.complete(), cursor_bytes.is_none());

        let secondary: SecondaryScanPage<RetractionEntry> = SecondaryScanPage {
            rows: Vec::new(),
            next,
            cost: ScanCost::default(),
        };
        prop_assert_eq!(secondary.complete(), cursor_bytes.is_none());
    }

    #[test]
    fn prop_index_error_class_and_display_non_empty(
        variant in 0_u8..9,
        schema_ver in any::<u64>(),
        limit in any::<usize>(),
        msg in "[a-z0-9 _-]{1,32}",
    ) {
        let (err, expected_class) = match variant {
            0 => (IndexError::Storage(msg), "storage"),
            1 => (IndexError::Unavailable("meta"), "index_unavailable"),
            2 => (IndexError::UnsupportedSchema(schema_ver), "unsupported_schema"),
            3 => (
                IndexError::Corrupt {
                    table: "spo",
                    problem: "bad key",
                },
                "index_corrupt",
            ),
            4 => (IndexError::CursorMismatch, "cursor_mismatch"),
            5 => (IndexError::LimitOutOfRange(limit), "limit_out_of_range"),
            6 => (IndexError::InvalidRange, "invalid_range"),
            7 => (
                IndexError::ValueTooLarge {
                    field: "summary",
                    len: MAX_SUMMARY_BYTES + 1,
                    max: MAX_SUMMARY_BYTES,
                },
                "value_too_large",
            ),
            _ => (
                IndexError::Conflict {
                    table: "graph_type_time",
                    problem: "value mismatch",
                },
                "index_conflict",
            ),
        };
        prop_assert_eq!(err.class(), expected_class);
        prop_assert!(!err.to_string().is_empty());
    }

    #[test]
    fn prop_schema_and_cap_constants_invariants(_unit in Just(())) {
        prop_assert_eq!(INDEX_SCHEMA, 2);
        prop_assert!(ROW_CEILING > 0);
        prop_assert_eq!(WILLOW_VALUE_BYTES, 72);
        prop_assert!(MAX_TYPE_TAG_BYTES > 0);
        prop_assert!(MAX_WILLOW_PATH_BYTES > 0);
        prop_assert!(MAX_TYPE_TAG_BYTES <= MAX_SUMMARY_BYTES);
    }
}
