#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based audit tests for `id_store::graph_query_ir`.
//!
//! Producer batch: `id-store-audit-graph-query-ir-20261229-114846-v1` (Refs #4405).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use id_core::graph::cursor::CursorError;
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, MAX_PATTERNS, Query as CoreQuery,
    QueryError as CoreQueryError, TermPattern as CoreTermPattern,
    TriplePattern as CoreTriplePattern, Variable,
};
use id_core::graph::term::Term as CoreTerm;
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{
    AssertionKey, GraphIndex, IndexError, IndexedTriple, Pattern, ROW_CEILING,
};
use id_store::graph_query_ir::{
    Clause, DEFAULT_MAX_INTERMEDIATE_ROWS, GraphJoinIR, GraphQueryIR, HARD_MAX_INTERMEDIATE_ROWS,
    JoinQuery, JoinSortSpec, QueryError, SortDirection, Term,
};
use proptest::prelude::*;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

struct TempIndexPath(PathBuf);

impl TempIndexPath {
    fn new(tag: &str) -> Self {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!(
            "id-store-audit-gqir-114846-{tag}-{}-{id}.redb",
            std::process::id()
        )))
    }
}

impl Drop for TempIndexPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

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

fn make_var(name: &str) -> Result<Variable, TestCaseError> {
    Variable::new(name).map_err(|_| TestCaseError::fail("valid variable name rejected"))
}

proptest! {
    #[test]
    fn query_error_conversions_preserve_classes_and_display(
        scanned in 0u64..100_000u64,
        bad_limit in 0usize..10_000usize,
    ) {
        let from_idx_mismatch = QueryError::from(IndexError::CursorMismatch);
        prop_assert_eq!(from_idx_mismatch.class(), "cursor_mismatch");
        let mismatch_text = format!("{from_idx_mismatch}");
        prop_assert!(!mismatch_text.is_empty());

        let from_idx_limit = QueryError::from(IndexError::LimitOutOfRange(bad_limit));
        prop_assert!(matches!(from_idx_limit, QueryError::Index(IndexError::LimitOutOfRange(n)) if n == bad_limit));
        prop_assert!(!from_idx_limit.class().is_empty());
        let limit_text = format!("{from_idx_limit}");
        prop_assert!(!limit_text.is_empty());

        let from_cur_exp = QueryError::from(CursorError::Expired);
        prop_assert_eq!(&from_cur_exp, &QueryError::CursorExpired);
        prop_assert_eq!(from_cur_exp.class(), "cursor_expired");

        let from_cur_mis = QueryError::from(CursorError::Mismatch);
        prop_assert_eq!(&from_cur_mis, &QueryError::CursorMismatch);
        prop_assert_eq!(from_cur_mis.class(), "cursor_mismatch");

        let from_core_budget = QueryError::from(CoreQueryError::BudgetExceeded { scanned });
        prop_assert_eq!(&from_core_budget, &QueryError::BudgetExceeded { scanned });
        prop_assert_eq!(from_core_budget.class(), "budget_exceeded");
        let budget_text = format!("{from_core_budget}");
        prop_assert!(!budget_text.is_empty());

        let from_core_unauth = QueryError::from(CoreQueryError::UnauthorizedGraph);
        prop_assert_eq!(&from_core_unauth, &QueryError::UnauthorizedGraph);
        prop_assert_eq!(from_core_unauth.class(), "unauthorized_graph");
    }

    #[test]
    fn sort_direction_serde_and_spec_roundtrip(
        var_name in "[a-z][a-z0-9_]{0,16}",
        is_asc in any::<bool>(),
    ) {
        let dir = if is_asc {
            SortDirection::Asc
        } else {
            SortDirection::Desc
        };
        let encoded = serde_json::to_string(&dir);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let expected_json = if is_asc { "\"asc\"" } else { "\"desc\"" };
            prop_assert_eq!(json.as_str(), expected_json);
            let decoded: Result<SortDirection, _> = serde_json::from_str(&json);
            prop_assert!(matches!(decoded, Ok(d) if d == dir));
        }

        let spec = JoinSortSpec::new(var_name.clone(), dir);
        prop_assert_eq!(spec.variable, var_name);
        prop_assert_eq!(spec.direction, dir);
    }

    #[test]
    fn graph_join_ir_enforces_structural_cap_and_sort_invariants(
        valid_cap in 1usize..=HARD_MAX_INTERMEDIATE_ROWS,
        over_delta in 1usize..=50_000usize,
        is_asc in any::<bool>(),
    ) {
        let empty = CoreQuery {
            patterns: Vec::new(),
            projection: Vec::new(),
            limit: Some(1),
            cursor: None,
        };
        prop_assert!(matches!(GraphJoinIR::new(empty), Err(QueryError::InvalidPattern(_))));

        let var_s = make_var("s")?;
        let var_o = make_var("o")?;
        let var_unbound = make_var("missing")?;

        let pat = CoreTriplePattern {
            graph: Some(LogicalGraphId::new([3u8; 32])),
            subject: Some(CoreTermPattern::Var(var_s.clone())),
            predicate: Some(CoreTermPattern::Exact(CoreTerm::typed(1, b"rel".to_vec()))),
            object: Some(CoreTermPattern::Var(var_o.clone())),
        };

        let oversized = CoreQuery {
            patterns: vec![pat.clone(); MAX_PATTERNS + 1],
            projection: vec![var_s.clone()],
            limit: Some(1),
            cursor: None,
        };
        prop_assert!(matches!(GraphJoinIR::new(oversized), Err(QueryError::InvalidPattern(_))));

        let unbound_proj = CoreQuery {
            patterns: vec![pat.clone()],
            projection: vec![var_unbound],
            limit: Some(1),
            cursor: None,
        };
        prop_assert!(matches!(GraphJoinIR::new(unbound_proj), Err(QueryError::InvalidPattern(_))));

        let valid = CoreQuery {
            patterns: vec![pat],
            projection: vec![var_s, var_o],
            limit: Some(10),
            cursor: None,
        };
        let Ok(ir) = GraphJoinIR::new(valid.clone()) else {
            prop_assert!(false, "valid CoreQuery must construct GraphJoinIR");
            return Ok(());
        };
        prop_assert_eq!(ir.query(), &valid);
        prop_assert_eq!(ir.max_intermediate_rows(), DEFAULT_MAX_INTERMEDIATE_ROWS);
        prop_assert!(ir.sort().is_none());

        prop_assert!(matches!(
            ir.clone().with_max_intermediate_rows(0),
            Err(QueryError::InvalidPattern(_))
        ));
        prop_assert!(matches!(
            ir.clone().with_max_intermediate_rows(HARD_MAX_INTERMEDIATE_ROWS.saturating_add(over_delta)),
            Err(QueryError::InvalidPattern(_))
        ));

        let Ok(bounded) = ir.with_max_intermediate_rows(valid_cap) else {
            prop_assert!(false, "cap within 1..=HARD_MAX_INTERMEDIATE_ROWS must succeed");
            return Ok(());
        };
        prop_assert_eq!(bounded.max_intermediate_rows(), valid_cap);

        let dir = if is_asc { SortDirection::Asc } else { SortDirection::Desc };
        prop_assert!(matches!(
            bounded.clone().with_sort(JoinSortSpec::new("not_bound", dir)),
            Err(QueryError::InvalidPattern(_))
        ));
        let Ok(sorted) = bounded.with_sort(JoinSortSpec::new("s", dir)) else {
            prop_assert!(false, "bound sort variable must succeed");
            return Ok(());
        };
        prop_assert_eq!(sorted.sort(), Some(&JoinSortSpec::new("s", dir)));
    }

    #[test]
    fn graph_query_ir_scan_enforces_limits_disclosure_and_malformed_cursors(
        graph_byte in any::<u8>(),
        over_delta in 1usize..=100usize,
        bad_cursor in prop::collection::vec(any::<u8>(), 1..=48),
    ) {
        let temp = TempIndexPath::new("scan");
        let Ok(index) = GraphIndex::open(&temp.0) else {
            prop_assert!(false, "temp GraphIndex must open");
            return Ok(());
        };
        // A fresh index has no tables and open_read_session fails until
        // the first write; production's own scan tests rebuild first
        // (src/graph_query_ir.rs low_disclosure_denial_is_an_empty_zero_cost_page).
        let seed = IndexedTriple {
            key: AssertionKey {
                record: [1; 32],
                index: 0,
            },
            graph: [7; 32],
            subject: b"subject".to_vec(),
            predicate: b"predicate".to_vec(),
            object: vec![1],
        };
        if index.rebuild([seed]).is_err() {
            prop_assert!(false, "seed rebuild must succeed");
            return Ok(());
        }

        let pattern = Pattern {
            graph: [graph_byte; 32],
            subject: None,
            predicate: None,
            object: None,
        };
        let ir = GraphQueryIR::new(pattern.clone());
        prop_assert_eq!(ir.pattern(), &pattern);

        let allow = StaticPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        prop_assert_eq!(
            ir.scan(&index, &allow, None, 0),
            Err(QueryError::Index(IndexError::LimitOutOfRange(0)))
        );
        let over_limit = ROW_CEILING.saturating_add(over_delta);
        prop_assert_eq!(
            ir.scan(&index, &allow, None, over_limit),
            Err(QueryError::Index(IndexError::LimitOutOfRange(over_limit)))
        );

        let deny_disclose = StaticPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        prop_assert_eq!(
            ir.scan(&index, &deny_disclose, None, 1),
            Err(QueryError::UnauthorizedGraph)
        );

        let deny_low = StaticPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let low_page = ir.scan(&index, &deny_low, None, 1);
        prop_assert!(matches!(low_page, Ok(ref p) if p.rows.is_empty() && p.next_cursor.is_none()));

        // Malformed cursor bytes must fail with CursorMismatch under both readable and LowDisclosure.
        prop_assert_eq!(
            ir.scan(&index, &allow, Some(&bad_cursor), 1),
            Err(QueryError::CursorMismatch)
        );
        prop_assert_eq!(
            ir.scan(&index, &deny_low, Some(&bad_cursor), 1),
            Err(QueryError::CursorMismatch)
        );
    }

    #[test]
    fn join_query_preserves_clause_sequence(
        count in 0usize..=6usize,
        graph_byte in any::<u8>(),
    ) {
        let clauses: Vec<Clause> = (0..count)
            .map(|idx| Clause {
                graph: [graph_byte; 32],
                subject: Term::Var(format!("s{idx}")),
                // Production Term has only Var/Const
                // (src/graph_query_ir.rs:537-542): Exact is Const, and a
                // wildcard is an unbound Var.
                predicate: Term::Const(vec![1u8]),
                object: Term::Var(format!("o{idx}")),
            })
            .collect();
        let jq = JoinQuery::new(clauses.clone());
        prop_assert_eq!(jq.clauses(), clauses.as_slice());
    }
}
