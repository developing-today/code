#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::graph_query_ir`
//! (`pkgs/id/crates/id-store/src/graph_query_ir.rs`).
//!
//! Validates intermediate-row constants, `QueryError::class()` & `Display`
//! stability, `ROW_CEILING` limit checks, `LowDisclosure` vs
//! `DiscloseUnauthorized` graph authorization, and authority-bound cursor
//! pagination / expiry / mismatch invariants.

use std::collections::BTreeSet;

use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{
    AssertionKey, GraphIndex, IndexBatch, IndexError, IndexedTriple, Pattern, ROW_CEILING,
};
use id_store::graph_query_ir::{
    DEFAULT_MAX_INTERMEDIATE_ROWS, GraphQueryIR, HARD_MAX_INTERMEDIATE_ROWS, QueryError,
};
use proptest::prelude::*;

struct TestPolicy {
    allowed: BTreeSet<[u8; 32]>,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for TestPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

#[test]
fn query_ir_constants_and_error_classes_are_well_formed() {
    assert_eq!(DEFAULT_MAX_INTERMEDIATE_ROWS, 10_000);
    assert_eq!(HARD_MAX_INTERMEDIATE_ROWS, 100_000);

    let variants = [
        QueryError::UnauthorizedGraph,
        QueryError::CursorExpired,
        QueryError::CursorMismatch,
        QueryError::SnapshotChanged,
        QueryError::BudgetExceeded { scanned: 42 },
        QueryError::IntermediateRowsExceeded {
            rows: 11,
            limit: 10,
        },
        QueryError::InvalidPattern("empty"),
        QueryError::InvalidTermEncoding,
        QueryError::Index(IndexError::LimitOutOfRange(0)),
    ];
    for err in &variants {
        let cls = err.class();
        assert!(!cls.is_empty());
        assert!(cls.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        assert!(!err.to_string().is_empty());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn graph_query_ir_enforces_limits_disclosure_and_cursor_binding(
        graph in any::<[u8; 32]>(),
        subjects in prop::collection::vec(prop::collection::vec(b'a'..=b'z', 1..8), 2..=6),
        page_size in 1_usize..=3,
        excess_limit in 1_usize..64,
        gen_start in 0_u64..100,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let idx = GraphIndex::open(dir.path().join("ir.redb")).unwrap();

        let mut triples = Vec::new();
        for (i, subj) in subjects.iter().enumerate() {
            let mut rec = [0_u8; 32];
            rec[0] = (i as u8).wrapping_add(1);
            triples.push(IndexedTriple {
                key: AssertionKey {
                    record: rec,
                    index: i as u32,
                },
                graph,
                subject: subj.clone(),
                predicate: b"p".to_vec(),
                object: b"o".to_vec(),
            });
        }
        idx.rebuild_all(IndexBatch {
            triples: triples.clone(),
            ..IndexBatch::default()
        })
        .unwrap();

        let pattern = Pattern {
            graph,
            subject: None,
            predicate: Some(b"p".to_vec()),
            object: None,
        };
        let ir = GraphQueryIR::new(pattern.clone());
        prop_assert_eq!(ir.pattern(), &pattern);

        // Unauthorized graph under DiscloseUnauthorized vs LowDisclosure.
        let deny_disclose = TestPolicy {
            allowed: BTreeSet::new(),
            generation: gen_start,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        prop_assert_eq!(
            ir.scan(&idx, &deny_disclose, None, page_size),
            Err(QueryError::UnauthorizedGraph)
        );

        let deny_low = TestPolicy {
            allowed: BTreeSet::new(),
            generation: gen_start,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let hidden_page = ir.scan(&idx, &deny_low, None, page_size).unwrap();
        prop_assert!(hidden_page.rows.is_empty());
        prop_assert_eq!(hidden_page.next_cursor, None);
        prop_assert_eq!(hidden_page.cost.scanned_rows, 0);

        let mut allowed = BTreeSet::new();
        allowed.insert(graph);
        let allow_policy = TestPolicy {
            allowed: allowed.clone(),
            generation: gen_start,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        // Limit bounds: 0 and > ROW_CEILING fail closed.
        prop_assert_eq!(
            ir.scan(&idx, &allow_policy, None, 0),
            Err(QueryError::Index(IndexError::LimitOutOfRange(0)))
        );
        let too_large = ROW_CEILING + excess_limit;
        prop_assert_eq!(
            ir.scan(&idx, &allow_policy, None, too_large),
            Err(QueryError::Index(IndexError::LimitOutOfRange(too_large)))
        );

        // Full single-shot scan vs paginated cursor scan must match row-for-row.
        let full = ir.scan(&idx, &allow_policy, None, ROW_CEILING).unwrap();
        prop_assert_eq!(full.next_cursor, None);

        let mut collected = Vec::new();
        let mut cursor: Option<Vec<u8>> = None;
        let mut first_cursor: Option<Vec<u8>> = None;
        loop {
            let page = ir
                .scan(&idx, &allow_policy, cursor.as_deref(), page_size)
                .unwrap();
            prop_assert!(page.rows.len() <= page_size);
            collected.extend(page.rows);
            if first_cursor.is_none() {
                first_cursor.clone_from(&page.next_cursor);
            }
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        prop_assert_eq!(collected, full.rows);

        // If pagination produced a cursor, verify authority-generation expiry and query mismatch.
        if let Some(c) = first_cursor {
            let bumped_policy = TestPolicy {
                allowed,
                generation: gen_start.saturating_add(1),
                disclosure: DisclosureProfile::DiscloseUnauthorized,
            };
            prop_assert_eq!(
                ir.scan(&idx, &bumped_policy, Some(&c), page_size),
                Err(QueryError::CursorExpired)
            );

            let other_ir = GraphQueryIR::new(Pattern {
                graph,
                subject: None,
                predicate: Some(b"other_pred".to_vec()),
                object: None,
            });
            prop_assert_eq!(
                other_ir.scan(&idx, &allow_policy, Some(&c), page_size),
                Err(QueryError::CursorMismatch)
            );
        }
    }
}
