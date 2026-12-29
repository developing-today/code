#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::graph_query_ir` (`GraphQueryIR::scan`,
//! limit bounds, disclosure profiles, and cursor rejection).

use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{GraphIndex, IndexError, Pattern, ROW_CEILING};
use id_store::graph_query_ir::{
    DEFAULT_MAX_INTERMEDIATE_ROWS, GraphQueryIR, HARD_MAX_INTERMEDIATE_ROWS, QueryError,
};
use proptest::prelude::*;
use tempfile::TempDir;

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn scan_rejects_zero_and_over_ceiling_limits(
        graph in any::<[u8; 32]>(),
        over in 1usize..1024,
    ) {
        prop_assert!(DEFAULT_MAX_INTERMEDIATE_ROWS <= HARD_MAX_INTERMEDIATE_ROWS);
        let dir = TempDir::new().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        let policy = StaticPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });

        let zero_err = query.scan(&index, &policy, None, 0).unwrap_err();
        prop_assert_eq!(zero_err, QueryError::Index(IndexError::LimitOutOfRange(0)));

        let too_high = ROW_CEILING + over;
        let high_err = query.scan(&index, &policy, None, too_high).unwrap_err();
        prop_assert_eq!(
            high_err,
            QueryError::Index(IndexError::LimitOutOfRange(too_high))
        );
    }

    #[test]
    fn scan_enforces_disclosure_profile_on_unreadable_graph(
        graph in any::<[u8; 32]>(),
        limit in 1usize..=64,
    ) {
        let dir = TempDir::new().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        // A fresh index has no tables until rebuild runs (GraphIndex::open
        // docs); scan reads full index state, so initialize the empty
        // index first (the audit_114201 sibling pattern).
        index.rebuild(std::iter::empty()).unwrap();
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });

        let disclose = StaticPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let err = query.scan(&index, &disclose, None, limit).unwrap_err();
        prop_assert_eq!(&err, &QueryError::UnauthorizedGraph);
        prop_assert_eq!(err.class(), "unauthorized_graph");

        let low_disclosure = StaticPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let page = query.scan(&index, &low_disclosure, None, limit).unwrap();
        prop_assert!(page.rows.is_empty());
        prop_assert!(page.next_cursor.is_none());
    }

    #[test]
    fn scan_rejects_malformed_cursor_bytes(
        graph in any::<[u8; 32]>(),
        garbage in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let dir = TempDir::new().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        // Same initialization as the scan_enforces test above: scan
        // consults full index state before it validates the cursor, so
        // without a rebuild the error is Index(Unavailable) instead of
        // the CursorMismatch this test asserts.
        index.rebuild(std::iter::empty()).unwrap();
        let policy = StaticPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });

        let err = query.scan(&index, &policy, Some(&garbage), 16).unwrap_err();
        prop_assert_eq!(&err, &QueryError::CursorMismatch);
        prop_assert_eq!(err.class(), "cursor_mismatch");
    }
}
