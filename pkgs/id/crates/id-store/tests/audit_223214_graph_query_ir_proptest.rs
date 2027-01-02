//! Additive property-based audit suite for `id_store::graph_query_ir`
//! (run `223214`, Refs #4405, #20785).
//!
//! Covers `GraphQueryIR::scan` limit-range enforcement (`limit == 0` and
//! `limit > ROW_CEILING`), `DisclosureProfile::LowDisclosure` vs
//! `DiscloseUnauthorized` parity on unreadable graphs, malformed cursor
//! rejection (`CursorMismatch`), and `QueryError::class` stability.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use proptest::prelude::*;

use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{GraphIndex, IndexError, Pattern, ROW_CEILING};
use id_store::graph_query_ir::{GraphQueryIR, QueryError};

struct StaticPolicy {
    readable: bool,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for StaticPolicy {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.readable
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

fn open_temp_index(dir: &tempfile::TempDir) -> GraphIndex {
    // A new index file has no tables until rebuild runs and reports
    // Unavailable("meta") (graph_index/mod.rs GraphIndex::open docs).
    let index = GraphIndex::open(dir.path().join("query_ir.redb")).unwrap();
    index.rebuild(Vec::new()).unwrap();
    index
}

fn arb_graph() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #[test]
    fn zero_or_oversized_limit_rejected_before_authorization(
        graph in arb_graph(),
        readable in any::<bool>(),
        generation in any::<u64>(),
        over in 1usize..=1024usize,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let index = open_temp_index(&dir);
        let ir = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let policy = StaticPolicy {
            readable,
            generation,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let err_zero = ir.scan(&index, &policy, None, 0).unwrap_err();
        prop_assert_eq!(err_zero, QueryError::Index(IndexError::LimitOutOfRange(0)));

        let too_big = ROW_CEILING.saturating_add(over);
        let err_over = ir.scan(&index, &policy, None, too_big).unwrap_err();
        prop_assert_eq!(err_over, QueryError::Index(IndexError::LimitOutOfRange(too_big)));
    }

    #[test]
    fn unreadable_graph_respects_disclosure_profile(
        graph in arb_graph(),
        generation in any::<u64>(),
        limit in 1usize..=64usize,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let index = open_temp_index(&dir);
        let ir = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });

        let disclose = StaticPolicy {
            readable: false,
            generation,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let err = ir.scan(&index, &disclose, None, limit).unwrap_err();
        prop_assert_eq!(err.clone(), QueryError::UnauthorizedGraph);
        prop_assert_eq!(err.class(), "unauthorized_graph");

        let low = StaticPolicy {
            readable: false,
            generation,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let page = ir.scan(&index, &low, None, limit).unwrap();
        prop_assert!(page.rows.is_empty());
        prop_assert!(page.next_cursor.is_none());
    }

    #[test]
    fn malformed_cursor_always_fails_with_cursor_mismatch(
        graph in arb_graph(),
        readable in any::<bool>(),
        generation in any::<u64>(),
        garbage in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let index = open_temp_index(&dir);
        let ir = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let policy = StaticPolicy {
            readable,
            generation,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let err = ir.scan(&index, &policy, Some(&garbage), 16).unwrap_err();
        prop_assert_eq!(err.clone(), QueryError::CursorMismatch);
        prop_assert_eq!(err.class(), "cursor_mismatch");
    }
}

#[test]
fn query_error_classes_are_stable() {
    assert_eq!(QueryError::UnauthorizedGraph.class(), "unauthorized_graph");
    assert_eq!(QueryError::CursorExpired.class(), "cursor_expired");
    assert_eq!(QueryError::CursorMismatch.class(), "cursor_mismatch");
    assert_eq!(QueryError::SnapshotChanged.class(), "snapshot_changed");
    assert_eq!(
        QueryError::BudgetExceeded { scanned: 1 }.class(),
        "budget_exceeded"
    );
    assert_eq!(
        QueryError::IntermediateRowsExceeded {
            rows: 11,
            limit: 10
        }
        .class(),
        "intermediate_rows_exceeded"
    );
    assert_eq!(
        QueryError::InvalidPattern("empty").class(),
        "invalid_pattern"
    );
    assert_eq!(
        QueryError::InvalidTermEncoding.class(),
        "invalid_term_encoding"
    );
}
