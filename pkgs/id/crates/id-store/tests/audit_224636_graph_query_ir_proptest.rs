//! Property-based tests for `id_store::graph_query_ir` (audit run 224636).

use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{
    AssertionKey, GraphIndex, IndexError, IndexedTriple, Pattern, ROW_CEILING, ScanCost,
};
use id_store::graph_query_ir::{GraphQueryIR, QueryError};
use proptest::prelude::*;

struct TestPolicy {
    readable: bool,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for TestPolicy {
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

fn make_row(record: u8, object: u8) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [record; 32],
            index: 0,
        },
        graph: [7; 32],
        subject: b"subject".to_vec(),
        predicate: b"predicate".to_vec(),
        object: vec![object],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_pagination_concatenation_matches_single_page_scan(
        seeds in prop::collection::btree_set(1u8..=40u8, 1..=14),
        page_limit in 1usize..=5usize,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let path = dir.path().join("graph.redb");
        let Ok(index) = GraphIndex::open(&path) else {
            return Err(TestCaseError::fail("GraphIndex::open failed"));
        };
        let rows: Vec<IndexedTriple> = seeds.iter().map(|s| make_row(*s, *s)).collect();
        if index.rebuild(rows).is_err() {
            return Err(TestCaseError::fail("GraphIndex::rebuild failed"));
        }

        let query = GraphQueryIR::new(Pattern {
            graph: [7; 32],
            subject: Some(b"subject".to_vec()),
            predicate: None,
            object: None,
        });
        let policy = TestPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let Ok(full) = query.scan(&index, &policy, None, ROW_CEILING) else {
            return Err(TestCaseError::fail("full scan failed"));
        };
        prop_assert!(full.next_cursor.is_none());

        let mut collected = Vec::new();
        let mut cursor: Option<Vec<u8>> = None;
        for _ in 0..=seeds.len() {
            let Ok(page) = query.scan(&index, &policy, cursor.as_deref(), page_limit) else {
                return Err(TestCaseError::fail("paginated scan failed"));
            };
            prop_assert!(page.rows.len() <= page_limit);
            collected.extend(page.rows);
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => {
                    cursor = None;
                    break;
                }
            }
        }
        prop_assert!(cursor.is_none());
        prop_assert_eq!(collected, full.rows);
    }

    #[test]
    fn prop_cursor_rejects_authority_epoch_change_and_pattern_mismatch(
        gen_a in 1u64..=100u64,
        delta in 1u64..=50u64,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let path = dir.path().join("cursor.redb");
        let Ok(index) = GraphIndex::open(&path) else {
            return Err(TestCaseError::fail("GraphIndex::open failed"));
        };
        if index.rebuild([make_row(1, 10), make_row(2, 20), make_row(3, 30)]).is_err() {
            return Err(TestCaseError::fail("GraphIndex::rebuild failed"));
        }

        let query = GraphQueryIR::new(Pattern {
            graph: [7; 32],
            subject: Some(b"subject".to_vec()),
            predicate: None,
            object: None,
        });
        let policy = TestPolicy {
            readable: true,
            generation: gen_a,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let Ok(first) = query.scan(&index, &policy, None, 1) else {
            return Err(TestCaseError::fail("first page scan failed"));
        };
        let Some(cursor) = first.next_cursor else {
            return Err(TestCaseError::fail("expected next_cursor for 3-row index"));
        };

        // Authority generation bump must expire cursor.
        let bumped = TestPolicy {
            readable: true,
            generation: gen_a.saturating_add(delta),
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        prop_assert!(matches!(
            query.scan(&index, &bumped, Some(&cursor), 1),
            Err(QueryError::CursorExpired)
        ));

        // Different pattern must reject cursor as CursorMismatch.
        let other_query = GraphQueryIR::new(Pattern {
            graph: [7; 32],
            subject: None,
            predicate: Some(b"predicate".to_vec()),
            object: None,
        });
        prop_assert!(matches!(
            other_query.scan(&index, &policy, Some(&cursor), 1),
            Err(QueryError::CursorMismatch)
        ));

        // Snapshot mutation must expire cursor.
        if index.rebuild([make_row(1, 10), make_row(4, 40), make_row(5, 50)]).is_err() {
            return Err(TestCaseError::fail("second rebuild failed"));
        }
        prop_assert!(matches!(
            query.scan(&index, &policy, Some(&cursor), 1),
            Err(QueryError::CursorExpired)
        ));
    }

    #[test]
    fn prop_disclosure_profile_and_limit_bounds_enforced(
        over_delta in 1usize..=64usize,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("tempdir creation failed"));
        };
        let path = dir.path().join("disclosure.redb");
        let Ok(index) = GraphIndex::open(&path) else {
            return Err(TestCaseError::fail("GraphIndex::open failed"));
        };
        if index.rebuild([make_row(1, 1)]).is_err() {
            return Err(TestCaseError::fail("GraphIndex::rebuild failed"));
        }

        let query = GraphQueryIR::new(Pattern {
            graph: [7; 32],
            subject: None,
            predicate: None,
            object: None,
        });
        let disclose_denied = TestPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let low_denied = TestPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::LowDisclosure,
        };

        prop_assert!(matches!(
            query.scan(&index, &disclose_denied, None, 1),
            Err(QueryError::UnauthorizedGraph)
        ));
        let Ok(page) = query.scan(&index, &low_denied, None, 1) else {
            return Err(TestCaseError::fail("low-disclosure scan should succeed empty"));
        };
        prop_assert!(page.rows.is_empty());
        prop_assert!(page.next_cursor.is_none());
        prop_assert_eq!(page.cost, ScanCost::default());

        let allow = TestPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        prop_assert!(matches!(
            query.scan(&index, &allow, None, 0),
            Err(QueryError::Index(IndexError::LimitOutOfRange(0)))
        ));
        let too_large = ROW_CEILING.saturating_add(over_delta);
        prop_assert!(matches!(
            query.scan(&index, &allow, None, too_large),
            Err(QueryError::Index(IndexError::LimitOutOfRange(n))) if n == too_large
        ));
    }
}
