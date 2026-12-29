//! Property-based tests for `id_store::graph_query_ir`
//! (`GraphQueryIR`, `GraphJoinIR`, `QueryPage`, `QueryError`, `JoinSortSpec`,
//! `SortDirection`, cursor authority/snapshot binding, disclosure profiles,
//! and intermediate-row bounds).
//!
//! Producer audit slice: `pkgs/id/crates/id-store/src/graph_query_ir.rs`
//! (Refs #4405).

use std::collections::BTreeSet;

use id_core::graph::cursor::CursorError;
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, MAX_PATTERNS, Query as CoreQuery,
    QueryError as CoreQueryError, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::Term as CoreTerm;
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{
    AssertionKey, GraphIndex, IndexError, IndexedTriple, Pattern, ROW_CEILING, ScanCost,
};
use id_store::graph_query_ir::{
    DEFAULT_MAX_INTERMEDIATE_ROWS, GraphJoinIR, GraphQueryIR, HARD_MAX_INTERMEDIATE_ROWS,
    JoinSortSpec, QueryError, SortDirection,
};
use proptest::prelude::*;
use tempfile::TempDir;

#[derive(Debug, Clone)]
struct TestPolicy {
    readable: BTreeSet<[u8; 32]>,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for TestPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.readable.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

fn make_row(
    graph: [u8; 32],
    record: u8,
    index: u32,
    subject_tag: u8,
    object_tag: u8,
) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [record; 32],
            index,
        },
        graph,
        subject: vec![b's', subject_tag],
        predicate: b"pred".to_vec(),
        object: vec![b'o', object_tag],
    }
}

fn open_temp_index() -> Result<(TempDir, GraphIndex), TestCaseError> {
    let dir = TempDir::new()
        .map_err(|err| TestCaseError::fail(format!("failed to create tempdir: {err}")))?;
    let path = dir.path().join("graph_query_ir_audit.redb");
    let index = GraphIndex::open(&path)
        .map_err(|err| TestCaseError::fail(format!("failed to open GraphIndex: {err}")))?;
    Ok((dir, index))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn graph_query_ir_pagination_matches_full_scan_across_page_sizes(
        entries in prop::collection::vec((1_u8..40, 0_u8..3, 0_u8..64), 1..16),
        page_size in 1_usize..=6,
        filter_subject in prop::option::of(0_u8..3),
    ) {
        let (_dir, index) = open_temp_index()?;
        let graph = [7_u8; 32];

        // Deduplicate by (record, index) while building rows.
        let rows: Vec<IndexedTriple> = entries
            .iter()
            .enumerate()
            .map(|(i, &(rec, subj, obj))| {
                let idx = u32::try_from(i).unwrap_or(0);
                make_row(graph, rec, idx, subj, obj)
            })
            .collect();
        index
            .rebuild(rows)
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;

        let pattern = Pattern {
            graph,
            subject: filter_subject.map(|s| vec![b's', s]),
            predicate: None,
            object: None,
        };
        let ir = GraphQueryIR::new(pattern.clone());
        prop_assert_eq!(ir.pattern(), &pattern);

        let mut readable = BTreeSet::new();
        readable.insert(graph);
        let policy = TestPolicy {
            readable,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let full = ir
            .scan(&index, &policy, None, ROW_CEILING)
            .map_err(|err| TestCaseError::fail(format!("full scan failed: {err}")))?;
        prop_assert!(full.next_cursor.is_none());

        let mut paged = Vec::new();
        let mut cursor: Option<Vec<u8>> = None;
        let mut guard = 0_usize;
        loop {
            let page = ir
                .scan(&index, &policy, cursor.as_deref(), page_size)
                .map_err(|err| TestCaseError::fail(format!("paged scan failed: {err}")))?;
            prop_assert!(page.rows.len() <= page_size);
            paged.extend(page.rows);
            cursor = page.next_cursor;
            guard += 1;
            prop_assert!(guard <= 64, "pagination did not terminate");
            if cursor.is_none() {
                break;
            }
        }
        prop_assert_eq!(paged, full.rows);
    }

    #[test]
    fn graph_query_ir_rejects_out_of_range_limits(
        over_delta in 1_usize..10_000,
    ) {
        let (_dir, index) = open_temp_index()?;
        let graph = [9_u8; 32];
        let ir = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let mut readable = BTreeSet::new();
        readable.insert(graph);
        let policy = TestPolicy {
            readable,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let zero_err = ir.scan(&index, &policy, None, 0);
        prop_assert_eq!(zero_err, Err(QueryError::Index(IndexError::LimitOutOfRange(0))));

        let too_big = ROW_CEILING.saturating_add(over_delta);
        let over_err = ir.scan(&index, &policy, None, too_big);
        prop_assert_eq!(
            over_err,
            Err(QueryError::Index(IndexError::LimitOutOfRange(too_big)))
        );
    }

    #[test]
    fn graph_query_ir_cursor_binds_to_authority_query_and_snapshot(
        gen1 in 1_u64..1_000,
        gen_delta in 1_u64..100,
        corrupt_bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let (_dir, index) = open_temp_index()?;
        let graph = [11_u8; 32];
        index
            .rebuild([
                make_row(graph, 1, 0, 1, 10),
                make_row(graph, 2, 0, 1, 20),
                make_row(graph, 3, 0, 1, 30),
            ])
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;

        let ir = GraphQueryIR::new(Pattern {
            graph,
            subject: Some(vec![b's', 1]),
            predicate: None,
            object: None,
        });
        let mut readable = BTreeSet::new();
        readable.insert(graph);
        let policy = TestPolicy {
            readable: readable.clone(),
            generation: gen1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let first = ir
            .scan(&index, &policy, None, 1)
            .map_err(|err| TestCaseError::fail(format!("first page failed: {err}")))?;
        let Some(cursor) = first.next_cursor else {
            return Err(TestCaseError::fail("expected next_cursor for multi-row scan"));
        };

        // Authority generation change must expire the cursor.
        let bumped_policy = TestPolicy {
            readable: readable.clone(),
            generation: gen1.saturating_add(gen_delta),
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        prop_assert_eq!(
            ir.scan(&index, &bumped_policy, Some(&cursor), 1),
            Err(QueryError::CursorExpired)
        );

        // Different query pattern must fail with CursorMismatch.
        let other_ir = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        prop_assert_eq!(
            other_ir.scan(&index, &policy, Some(&cursor), 1),
            Err(QueryError::CursorMismatch)
        );

        // Arbitrary corrupted cursor bytes must fail cleanly without panicking.
        if corrupt_bytes != cursor {
            let res = ir.scan(&index, &policy, Some(&corrupt_bytes), 1);
            prop_assert!(matches!(
                res,
                Err(QueryError::CursorMismatch | QueryError::CursorExpired)
            ));
        }

        // Mutating the index snapshot must expire the cursor.
        index
            .rebuild([
                make_row(graph, 1, 0, 1, 10),
                make_row(graph, 2, 0, 1, 20),
                make_row(graph, 3, 0, 1, 30),
                make_row(graph, 4, 0, 1, 40),
            ])
            .map_err(|err| TestCaseError::fail(format!("second rebuild failed: {err}")))?;
        prop_assert_eq!(
            ir.scan(&index, &policy, Some(&cursor), 1),
            Err(QueryError::CursorExpired)
        );
    }

    #[test]
    fn graph_query_ir_enforces_disclosure_profiles_for_unreadable_graphs(
        graph_byte in any::<u8>(),
        generation in any::<u64>(),
    ) {
        let (_dir, index) = open_temp_index()?;
        let graph = [graph_byte; 32];
        index
            .rebuild([make_row(graph, 1, 0, 1, 1)])
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;

        let ir = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });

        let disclose_policy = TestPolicy {
            readable: BTreeSet::new(),
            generation,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        prop_assert_eq!(
            ir.scan(&index, &disclose_policy, None, 10),
            Err(QueryError::UnauthorizedGraph)
        );

        let low_disclosure_policy = TestPolicy {
            readable: BTreeSet::new(),
            generation,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let page = ir
            .scan(&index, &low_disclosure_policy, None, 10)
            .map_err(|err| TestCaseError::fail(format!("low-disclosure scan failed: {err}")))?;
        prop_assert!(page.rows.is_empty());
        prop_assert!(page.next_cursor.is_none());
        prop_assert_eq!(page.cost, ScanCost::default());
    }

    #[test]
    fn graph_join_ir_validates_patterns_bounds_and_sort_specs(
        valid_cap in 1_usize..=HARD_MAX_INTERMEDIATE_ROWS,
        over_delta in 1_usize..10_000,
        asc in any::<bool>(),
    ) {
        let Ok(bound_var) = Variable::new("s") else {
            return Err(TestCaseError::fail("valid variable 's' rejected"));
        };
        let Ok(unbound_var) = Variable::new("unbound") else {
            return Err(TestCaseError::fail("valid variable 'unbound' rejected"));
        };
        let single_pattern = TriplePattern {
            graph: Some(LogicalGraphId::new([3_u8; 32])),
            subject: Some(TermPattern::Var(bound_var.clone())),
            predicate: Some(TermPattern::Exact(CoreTerm::typed(1, b"p".to_vec()))),
            object: Some(TermPattern::Exact(CoreTerm::typed(1, b"o".to_vec()))),
        };

        // Empty patterns rejected.
        let empty = CoreQuery {
            patterns: Vec::new(),
            projection: Vec::new(),
            limit: None,
            cursor: None,
        };
        prop_assert!(matches!(
            GraphJoinIR::new(empty),
            Err(QueryError::InvalidPattern(_))
        ));

        // Too many patterns (> MAX_PATTERNS) rejected.
        let too_many = CoreQuery {
            patterns: vec![single_pattern.clone(); MAX_PATTERNS + 1],
            projection: vec![bound_var.clone()],
            limit: None,
            cursor: None,
        };
        prop_assert!(matches!(
            GraphJoinIR::new(too_many),
            Err(QueryError::InvalidPattern(_))
        ));

        // Unbound projection rejected.
        let bad_proj = CoreQuery {
            patterns: vec![single_pattern.clone()],
            projection: vec![unbound_var],
            limit: None,
            cursor: None,
        };
        prop_assert!(matches!(
            GraphJoinIR::new(bad_proj),
            Err(QueryError::InvalidPattern(_))
        ));

        // Valid query starts with DEFAULT_MAX_INTERMEDIATE_ROWS and no sort.
        let valid_query = CoreQuery {
            patterns: vec![single_pattern],
            projection: vec![bound_var],
            limit: Some(10),
            cursor: None,
        };
        let Ok(ir) = GraphJoinIR::new(valid_query) else {
            return Err(TestCaseError::fail("valid GraphJoinIR rejected"));
        };
        prop_assert_eq!(ir.max_intermediate_rows(), DEFAULT_MAX_INTERMEDIATE_ROWS);
        prop_assert!(ir.sort().is_none());

        // Zero and over-hard-cap intermediate row limits rejected.
        prop_assert!(matches!(
            ir.clone().with_max_intermediate_rows(0),
            Err(QueryError::InvalidPattern(_))
        ));
        prop_assert!(matches!(
            ir.clone()
                .with_max_intermediate_rows(HARD_MAX_INTERMEDIATE_ROWS.saturating_add(over_delta)),
            Err(QueryError::InvalidPattern(_))
        ));

        // Valid cap and bound sort spec accepted; unbound sort spec rejected.
        let direction = if asc {
            SortDirection::Asc
        } else {
            SortDirection::Desc
        };
        let Ok(capped) = ir.with_max_intermediate_rows(valid_cap) else {
            return Err(TestCaseError::fail("valid cap rejected"));
        };
        prop_assert_eq!(capped.max_intermediate_rows(), valid_cap);

        prop_assert!(matches!(
            capped.clone().with_sort(JoinSortSpec::new("unbound", direction)),
            Err(QueryError::InvalidPattern(_))
        ));
        let sort_spec = JoinSortSpec::new("s", direction);
        let Ok(sorted) = capped.with_sort(sort_spec.clone()) else {
            return Err(TestCaseError::fail("bound sort spec rejected"));
        };
        prop_assert_eq!(sorted.sort(), Some(&sort_spec));
    }

    #[test]
    fn query_error_conversions_and_classes_are_consistent(
        scanned in any::<u64>(),
        rows in any::<u64>(),
        limit in any::<u64>(),
    ) {
        let variants = [
            (QueryError::UnauthorizedGraph, "unauthorized_graph"),
            (QueryError::CursorExpired, "cursor_expired"),
            (QueryError::CursorMismatch, "cursor_mismatch"),
            (QueryError::SnapshotChanged, "snapshot_changed"),
            (QueryError::BudgetExceeded { scanned }, "budget_exceeded"),
            (
                QueryError::IntermediateRowsExceeded { rows, limit },
                "intermediate_rows_exceeded",
            ),
            (QueryError::InvalidPattern("bad"), "invalid_pattern"),
            (QueryError::InvalidTermEncoding, "invalid_term_encoding"),
        ];
        for (err, expected_class) in variants {
            prop_assert_eq!(err.class(), expected_class);
            prop_assert!(!format!("{err}").is_empty(), "expected the asserted condition to hold");
        }

        prop_assert_eq!(QueryError::from(CursorError::Expired), QueryError::CursorExpired);
        prop_assert_eq!(QueryError::from(CursorError::Mismatch), QueryError::CursorMismatch);
        prop_assert_eq!(
            QueryError::from(CoreQueryError::UnauthorizedGraph),
            QueryError::UnauthorizedGraph
        );
        prop_assert_eq!(
            QueryError::from(CoreQueryError::BudgetExceeded { scanned }),
            QueryError::BudgetExceeded { scanned }
        );
        prop_assert_eq!(
            QueryError::from(IndexError::CursorMismatch),
            QueryError::CursorMismatch
        );
    }
}
