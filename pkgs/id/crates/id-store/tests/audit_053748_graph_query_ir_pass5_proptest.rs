//! Pass-5 property-based audit suite for `id_store::graph_query_ir` (run `053748`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T05:37:48Z
//! - Local timestamp: 2026-12-30T23:37:48-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T05:37:48Z|2026-12-30T23:37:48-06:00`
//! - Refs: #21519, #27690, #27695, #27726
//!
//! Invariants covered:
//! 1. Multi-pattern `JoinQuery` 2-hop conjunction matches a ground-truth BTreeSet model,
//!    paginates losslessly with strictly increasing `JoinBinding` order, and rejects
//!    authority-epoch bumps (`CursorExpired`) and foreign queries (`CursorMismatch`).
//! 2. `GraphJoinIR` enforces `with_max_intermediate_rows` bounds (`1..=HARD_MAX_INTERMEDIATE_ROWS`)
//!    and `with_sort` bound-variable validation.
//! 3. `DisclosureProfile::DiscloseUnauthorized` vs `DisclosureProfile::LowDisclosure`
//!    semantics on both `GraphQueryIR::scan` and `JoinQuery::execute` (including zero scan cost).
//! 4. Same-count snapshot mutations invalidate `GraphQueryIR` cursors with `CursorExpired`
//!    while fresh scans reflect the updated index state.

use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Query as CoreQuery, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::Term as CoreTerm;
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern, ROW_CEILING};
use id_store::graph_query_ir::{
    Clause, GraphJoinIR, GraphQueryIR, HARD_MAX_INTERMEDIATE_ROWS, JoinBinding, JoinQuery,
    JoinSortSpec, QueryError, SortDirection, Term,
};
use proptest::prelude::*;

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

struct TestPolicy {
    readable: bool,
    epoch: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for TestPolicy {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.readable
    }

    fn authority_generation(&self) -> u64 {
        self.epoch
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

fn make_triple(
    record_id: u8,
    idx: u32,
    graph: [u8; 32],
    subj: &[u8],
    pred: &[u8],
    obj: &[u8],
) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [record_id; 32],
            index: idx,
        },
        graph,
        subject: subj.to_vec(),
        predicate: pred.to_vec(),
        object: obj.to_vec(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20))]

    /// Two-hop `JoinQuery` pagination must reconstruct the exact ground-truth
    /// relational join in strictly increasing order and fail closed on authority
    /// epoch bumps or mismatched queries.
    #[test]
    fn prop_join_query_two_hop_conjunction_and_keyset_pagination(
        hop1_edges in prop::collection::btree_set((0u8..4u8, 0u8..4u8), 1..=6),
        hop2_edges in prop::collection::btree_set((0u8..4u8, 0u8..4u8), 1..=6),
        page_limit in 1usize..=3usize,
        epoch in 1u64..100u64,
    ) {
        let dir = tempfile::tempdir().map_err(err_case)?;
        let index = GraphIndex::open(&dir.path().join("join.redb")).map_err(err_case)?;
        let graph = [9u8; 32];

        let mut rows = Vec::new();
        let mut idx_counter = 0u32;
        for &(x, y) in &hop1_edges {
            rows.push(make_triple(1, idx_counter, graph, &[x], b"p1", &[y]));
            idx_counter = idx_counter.saturating_add(1);
        }
        for &(y, z) in &hop2_edges {
            rows.push(make_triple(2, idx_counter, graph, &[y], b"p2", &[z]));
            idx_counter = idx_counter.saturating_add(1);
        }
        index.rebuild(rows).map_err(err_case)?;

        // Ground-truth join set: {(x, y, z) | (x, y) in hop1 && (y, z) in hop2}.
        let mut expected: BTreeSet<JoinBinding> = BTreeSet::new();
        for &(x, y1) in &hop1_edges {
            for &(y2, z) in &hop2_edges {
                if y1 == y2 {
                    let mut binding = BTreeMap::new();
                    binding.insert("x".to_owned(), vec![x]);
                    binding.insert("y".to_owned(), vec![y1]);
                    binding.insert("z".to_owned(), vec![z]);
                    expected.insert(binding);
                }
            }
        }

        let join = JoinQuery::new(vec![
            Clause {
                graph,
                subject: Term::Var("x".to_owned()),
                predicate: Term::Const(b"p1".to_vec()),
                object: Term::Var("y".to_owned()),
            },
            Clause {
                graph,
                subject: Term::Var("y".to_owned()),
                predicate: Term::Const(b"p2".to_vec()),
                object: Term::Var("z".to_owned()),
            },
        ]);
        let policy = TestPolicy {
            readable: true,
            epoch,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let mut collected = Vec::new();
        let mut cursor: Option<Vec<u8>> = None;
        let mut first_cursor: Option<Vec<u8>> = None;
        for _ in 0..=expected.len().saturating_add(2) {
            let page = join
                .execute(&index, &policy, cursor.as_deref(), page_limit)
                .map_err(err_case)?;
            prop_assert!(page.rows.len() <= page_limit);
            if first_cursor.is_none() {
                first_cursor = page.next_cursor.clone();
            }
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

        for pair in collected.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
        let expected_vec: Vec<JoinBinding> = expected.into_iter().collect();
        prop_assert_eq!(collected, expected_vec);

        if let Some(saved_cursor) = first_cursor {
            let bumped = TestPolicy {
                readable: true,
                epoch: epoch.saturating_add(1),
                disclosure: DisclosureProfile::DiscloseUnauthorized,
            };
            prop_assert!(matches!(
                join.execute(&index, &bumped, Some(&saved_cursor), page_limit),
                Err(QueryError::CursorExpired)
            ));

            let other_join = JoinQuery::new(vec![Clause {
                graph,
                subject: Term::Var("x".to_owned()),
                predicate: Term::Const(b"p1".to_vec()),
                object: Term::Var("y".to_owned()),
            }]);
            prop_assert!(matches!(
                other_join.execute(&index, &policy, Some(&saved_cursor), page_limit),
                Err(QueryError::CursorMismatch)
            ));
        }
    }

    /// `GraphJoinIR` enforces intermediate row caps (`1..=HARD_MAX_INTERMEDIATE_ROWS`)
    /// and rejects unbound sort variables while accepting bound variables.
    #[test]
    fn prop_graph_join_ir_validation_and_sort_bounds(
        valid_cap in 1usize..=HARD_MAX_INTERMEDIATE_ROWS,
        excess in 1usize..=500usize,
        desc in any::<bool>(),
    ) {
        let var_s = Variable::new("s").map_err(err_case)?;
        let var_o = Variable::new("o").map_err(err_case)?;
        let core_query = CoreQuery {
            patterns: vec![TriplePattern {
                graph: Some(LogicalGraphId::new([5u8; 32])),
                subject: Some(TermPattern::Var(var_s.clone())),
                predicate: Some(TermPattern::Exact(CoreTerm::typed(1, b"rel".to_vec()))),
                object: Some(TermPattern::Var(var_o.clone())),
            }],
            projection: vec![var_s, var_o],
            limit: Some(10),
            cursor: None,
        };

        let zero_err = GraphJoinIR::new(core_query.clone())
            .map_err(err_case)?
            .with_max_intermediate_rows(0);
        prop_assert!(matches!(zero_err, Err(QueryError::InvalidPattern(_))));
        if let Err(err) = zero_err {
            prop_assert_eq!(err.class(), "invalid_pattern");
        }

        let over_cap = HARD_MAX_INTERMEDIATE_ROWS.saturating_add(excess);
        let over_err = GraphJoinIR::new(core_query.clone())
            .map_err(err_case)?
            .with_max_intermediate_rows(over_cap);
        prop_assert!(matches!(over_err, Err(QueryError::InvalidPattern(_))));

        let direction = if desc {
            SortDirection::Desc
        } else {
            SortDirection::Asc
        };
        let unbound_err = GraphJoinIR::new(core_query.clone())
            .map_err(err_case)?
            .with_sort(JoinSortSpec::new("not_in_pattern", direction));
        prop_assert!(matches!(unbound_err, Err(QueryError::InvalidPattern(_))));

        let configured = GraphJoinIR::new(core_query)
            .map_err(err_case)?
            .with_max_intermediate_rows(valid_cap)
            .map_err(err_case)?
            .with_sort(JoinSortSpec::new("s", direction))
            .map_err(err_case)?;
        prop_assert_eq!(configured.max_intermediate_rows(), valid_cap);
        prop_assert_eq!(
            configured.sort(),
            Some(&JoinSortSpec::new("s", direction))
        );
    }

    /// Denied graphs must fail with `UnauthorizedGraph` under `DiscloseUnauthorized`
    /// and return empty zero-cost pages under `LowDisclosure` for both single-pattern
    /// and join queries.
    #[test]
    fn prop_low_disclosure_vs_disclose_unauthorized_on_join_and_single_scan(
        items in prop::collection::btree_set(1u8..=30u8, 1..=8),
        limit in 1usize..=8usize,
    ) {
        let dir = tempfile::tempdir().map_err(err_case)?;
        let index = GraphIndex::open(&dir.path().join("disc.redb")).map_err(err_case)?;
        let graph = [11u8; 32];
        let triples: Vec<IndexedTriple> = items
            .iter()
            .map(|&v| make_triple(v, 0, graph, b"s", b"p", &[v]))
            .collect();
        index.rebuild(triples).map_err(err_case)?;

        let single = GraphQueryIR::new(Pattern {
            graph,
            subject: Some(b"s".to_vec()),
            predicate: None,
            object: None,
        });
        let join = JoinQuery::new(vec![Clause {
            graph,
            subject: Term::Const(b"s".to_vec()),
            predicate: Term::Const(b"p".to_vec()),
            object: Term::Var("v".to_owned()),
        }]);

        let disclose_policy = TestPolicy {
            readable: false,
            epoch: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let single_denied = single.scan(&index, &disclose_policy, None, limit);
        prop_assert_eq!(&single_denied, &Err(QueryError::UnauthorizedGraph));
        if let Err(err) = single_denied {
            prop_assert_eq!(err.class(), "unauthorized_graph");
        }
        prop_assert_eq!(
            join.execute(&index, &disclose_policy, None, limit),
            Err(QueryError::UnauthorizedGraph)
        );

        let low_policy = TestPolicy {
            readable: false,
            epoch: 1,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let single_page = single
            .scan(&index, &low_policy, None, limit)
            .map_err(err_case)?;
        prop_assert!(single_page.rows.is_empty());
        prop_assert!(single_page.next_cursor.is_none());
        prop_assert_eq!(single_page.cost.scanned_rows, 0);

        let join_page = join
            .execute(&index, &low_policy, None, limit)
            .map_err(err_case)?;
        prop_assert!(join_page.rows.is_empty());
        prop_assert!(join_page.next_cursor.is_none());
        prop_assert_eq!(join_page.cost.scanned_rows, 0);
    }

    /// Rebuilding the index with the exact same triple count but a mutated object
    /// must invalidate an active `GraphQueryIR` cursor with `CursorExpired`.
    #[test]
    fn prop_same_count_snapshot_mutation_invalidates_graph_query_cursor(
        records in prop::collection::btree_set(1u8..=40u8, 2..=8),
        new_obj in 100u8..=250u8,
    ) {
        let dir = tempfile::tempdir().map_err(err_case)?;
        let index = GraphIndex::open(&dir.path().join("snap.redb")).map_err(err_case)?;
        let graph = [13u8; 32];
        let mut triples: Vec<IndexedTriple> = records
            .iter()
            .map(|&r| make_triple(r, 0, graph, b"subj", b"pred", &[r]))
            .collect();
        index.rebuild(triples.clone()).map_err(err_case)?;

        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: Some(b"subj".to_vec()),
            predicate: None,
            object: None,
        });
        let policy = TestPolicy {
            readable: true,
            epoch: 7,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let first = query.scan(&index, &policy, None, 1).map_err(err_case)?;
        let Some(cursor) = first.next_cursor else {
            return Err(TestCaseError::fail("expected continuation cursor for >=2 rows"));
        };

        // Mutate the last triple's object while keeping row count identical.
        if let Some(last) = triples.last_mut() {
            last.object = vec![new_obj];
        }
        index.rebuild(triples).map_err(err_case)?;

        let resumed = query.scan(&index, &policy, Some(&cursor), 1);
        prop_assert_eq!(&resumed, &Err(QueryError::CursorExpired));
        if let Err(err) = resumed {
            prop_assert_eq!(err.class(), "cursor_expired");
        }

        let fresh = query
            .scan(&index, &policy, None, ROW_CEILING)
            .map_err(err_case)?;
        prop_assert_eq!(fresh.rows.len(), records.len());
        prop_assert!(fresh.next_cursor.is_none());
    }
}
