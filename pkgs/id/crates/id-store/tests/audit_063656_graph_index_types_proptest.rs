#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::graph_index::types`
//! (`pkgs/id/crates/id-store/src/graph_index/types.rs`).
//!
//! Validates public constants, `Order` / `RetractionEntry` / `Continuation` /
//! `ScanPage` / `SecondaryScanPage` invariants, `IndexError::class()` &
//! `Display` stability, and live `GraphIndex` enforcement of `ROW_CEILING`,
//! range ordering (`start <= end`), and byte-cap validators.

use std::collections::HashSet;

use id_store::graph_index::{
    AssertionKey, AuthorSeqQuery, Continuation, GraphIndex, INDEX_SCHEMA, IndexBatch, IndexError,
    MAX_SUMMARY_BYTES, MAX_TYPE_TAG_BYTES, MAX_WILLOW_PATH_BYTES, Order, ROW_CEILING,
    RetractionEntry, ScanCost, ScanDirection, ScanPage, SecondaryScanPage, TypeTimeEntry,
    TypeTimeQuery, WILLOW_VALUE_BYTES, Willow3dQuery, WillowEntry,
};
use proptest::prelude::*;

#[test]
fn graph_index_constants_and_orders_are_well_formed() {
    assert_eq!(INDEX_SCHEMA, 2);
    assert_eq!(ROW_CEILING, 1_000);
    assert_eq!(MAX_TYPE_TAG_BYTES, 4 * 1024);
    assert_eq!(MAX_SUMMARY_BYTES, 64 * 1024);
    assert_eq!(MAX_WILLOW_PATH_BYTES, 4 * 1024);
    assert_eq!(WILLOW_VALUE_BYTES, 72);

    let names: Vec<&str> = Order::ALL.iter().map(|o| o.name()).collect();
    assert_eq!(names, vec!["spo", "pos", "osp"]);
    let unique: HashSet<&str> = names.into_iter().collect();
    assert_eq!(unique.len(), 3);
    assert!(Order::Spo < Order::Pos);
    assert!(Order::Pos < Order::Osp);
}

#[test]
fn index_error_classes_are_unique_and_display_non_empty() {
    let variants = [
        IndexError::Storage("io".to_owned()),
        IndexError::Unavailable("graph_spo"),
        IndexError::UnsupportedSchema(99),
        IndexError::Corrupt {
            table: "graph_spo",
            problem: "digest mismatch",
        },
        IndexError::CursorMismatch,
        IndexError::LimitOutOfRange(0),
        IndexError::InvalidRange,
        IndexError::ValueTooLarge {
            field: "type_tag",
            len: MAX_TYPE_TAG_BYTES + 1,
            max: MAX_TYPE_TAG_BYTES,
        },
        IndexError::Conflict {
            table: "graph_type_time",
            problem: "value differs",
        },
    ];

    let mut classes = HashSet::new();
    for err in &variants {
        let cls = err.class();
        assert!(!cls.is_empty());
        assert!(cls.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        assert!(classes.insert(cls), "duplicate error class {cls}");
        assert!(!err.to_string().is_empty());
    }
    assert_eq!(classes.len(), variants.len());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn continuation_round_trips_arbitrary_bytes(raw in prop::collection::vec(any::<u8>(), 0..256)) {
        let cont = Continuation::from_bytes(raw.clone());
        prop_assert_eq!(cont.as_bytes(), raw.as_slice());

        let complete_page = ScanPage {
            order: Order::Spo,
            rows: Vec::new(),
            next: None,
            cost: ScanCost::default(),
        };
        prop_assert!(complete_page.complete());

        let partial_page = ScanPage {
            order: Order::Pos,
            rows: Vec::new(),
            next: Some(cont.clone()),
            cost: ScanCost::default(),
        };
        prop_assert!(!partial_page.complete());

        let complete_sec: SecondaryScanPage<RetractionEntry> = SecondaryScanPage {
            rows: Vec::new(),
            next: None,
            cost: ScanCost::default(),
        };
        prop_assert!(complete_sec.complete());

        let partial_sec: SecondaryScanPage<RetractionEntry> = SecondaryScanPage {
            rows: Vec::new(),
            next: Some(cont),
            cost: ScanCost::default(),
        };
        prop_assert!(!partial_sec.complete());
    }

    #[test]
    fn retraction_entry_constructors_preserve_scope_and_ordering(
        graph in any::<[u8; 32]>(),
        target_record in any::<[u8; 32]>(),
        target_index in any::<u32>(),
        retraction_record in any::<[u8; 32]>(),
    ) {
        let key = AssertionKey {
            record: target_record,
            index: target_index,
        };
        let single = RetractionEntry::assertion(graph, key, retraction_record);
        let whole = RetractionEntry::whole_record(graph, target_record, retraction_record);

        prop_assert_eq!(single.graph, graph);
        prop_assert_eq!(single.target_record, target_record);
        prop_assert_eq!(single.target_index, Some(target_index));
        prop_assert_eq!(single.retraction_record, retraction_record);

        prop_assert_eq!(whole.graph, graph);
        prop_assert_eq!(whole.target_record, target_record);
        prop_assert_eq!(whole.target_index, None);
        prop_assert_eq!(whole.retraction_record, retraction_record);

        // `None < Some(_)` so whole-record tombstones sort before assertion-specific ones.
        prop_assert!(whole < single);
    }

    #[test]
    fn secondary_scans_enforce_limit_and_range_validators(
        graph in any::<[u8; 32]>(),
        author_pk in any::<[u8; 32]>(),
        hi in 0_u64..(u64::MAX - 1),
        delta in 1_u64..1_000,
        excess_limit in 1_usize..512,
        desc in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let idx = GraphIndex::open(dir.path().join("graph.redb")).unwrap();
        idx.rebuild_all(IndexBatch::default()).unwrap();

        let lo = hi.saturating_add(delta);
        let direction = if desc {
            ScanDirection::Desc
        } else {
            ScanDirection::Asc
        };

        let tt_query = TypeTimeQuery {
            graph,
            type_tag: b"note".to_vec(),
            time_start: Some(lo),
            time_end: Some(hi),
            direction,
            include_retracted: false,
        };
        prop_assert_eq!(
            idx.scan_type_time(&tt_query, None, 10),
            Err(IndexError::InvalidRange)
        );

        let tt_valid_range = TypeTimeQuery {
            time_start: Some(hi),
            time_end: Some(lo),
            ..tt_query
        };
        prop_assert_eq!(
            idx.scan_type_time(&tt_valid_range, None, 0),
            Err(IndexError::LimitOutOfRange(0))
        );
        let too_large = ROW_CEILING + excess_limit;
        prop_assert_eq!(
            idx.scan_type_time(&tt_valid_range, None, too_large),
            Err(IndexError::LimitOutOfRange(too_large))
        );

        let as_query = AuthorSeqQuery {
            graph,
            author_pk,
            seq_start: Some(lo),
            seq_end: Some(hi),
            direction,
            include_retracted: false,
        };
        prop_assert_eq!(
            idx.scan_author_seq(&as_query, None, 10),
            Err(IndexError::InvalidRange)
        );

        let w_query = Willow3dQuery {
            namespace_id: graph,
            subspace_id: Some(author_pk),
            path_prefix: b"/a".to_vec(),
            exact_path: false,
            time_start: Some(lo),
            time_end: Some(hi),
            include_retracted: false,
        };
        prop_assert_eq!(
            idx.scan_willow_3d(&w_query, None, 10),
            Err(IndexError::InvalidRange)
        );
    }

    #[test]
    fn rebuild_all_rejects_oversized_type_tag_and_willow_path(
        graph in any::<[u8; 32]>(),
        record in any::<[u8; 32]>(),
        extra in 1_usize..64,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let idx = GraphIndex::open(dir.path().join("graph_caps.redb")).unwrap();

        let bad_tt = IndexBatch {
            type_time: vec![TypeTimeEntry {
                graph,
                type_tag: vec![b'x'; MAX_TYPE_TAG_BYTES + extra],
                created_or_seq: 1,
                subject_id: b"s".to_vec(),
                key: AssertionKey { record, index: 0 },
                summary_bytes: Vec::new(),
            }],
            ..IndexBatch::default()
        };
        prop_assert_eq!(
            idx.rebuild_all(bad_tt),
            Err(IndexError::ValueTooLarge {
                field: "type_tag",
                len: MAX_TYPE_TAG_BYTES + extra,
                max: MAX_TYPE_TAG_BYTES,
            })
        );

        let bad_willow = IndexBatch {
            willow_3d: vec![WillowEntry {
                namespace_id: graph,
                subspace_id: record,
                path: vec![b'p'; MAX_WILLOW_PATH_BYTES + extra],
                timestamp: 1,
                record,
                payload_digest: [0_u8; 32],
                payload_len: 0,
                auth_ref: [0_u8; 32],
            }],
            ..IndexBatch::default()
        };
        prop_assert_eq!(
            idx.rebuild_all(bad_willow),
            Err(IndexError::ValueTooLarge {
                field: "willow_path",
                len: MAX_WILLOW_PATH_BYTES + extra,
                max: MAX_WILLOW_PATH_BYTES,
            })
        );
    }
}
