//! Property-based audit tests for `id_store::graph_query_ir`.
//!
//! Covers `GraphJoinIR` structural/bounds validation, `GraphQueryIR` pagination
//! equivalence and authority/query cursor binding, `DisclosureProfile`
//! enforcement, `JoinQuery` multi-clause model equivalence, and `GraphJoinIR`
//! deterministic sorted pagination (`Asc`/`Desc`) with cursor expiry checks.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, MAX_PATTERNS, Profile, Query as CoreQuery,
    TermPattern as CoreTermPattern, TriplePattern as CoreTriplePattern, Variable,
    canonical_term_bytes,
};
use id_core::graph::term::Term as CoreTerm;
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{
    AssertionKey, GraphIndex, IndexError, IndexedTriple, Pattern, ROW_CEILING, ScanCost,
};
use id_store::graph_query_ir::{
    Clause, DEFAULT_MAX_INTERMEDIATE_ROWS, GraphJoinIR, GraphQueryIR, HARD_MAX_INTERMEDIATE_ROWS,
    JoinBinding, JoinQuery, JoinSortSpec, QueryError, SortDirection, Term,
};
use proptest::prelude::*;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

struct TempIndexPath(PathBuf);

impl TempIndexPath {
    fn new(tag: &str) -> Self {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!(
            "id-store-audit-gqir-144545-{tag}-{}-{id}.redb",
            std::process::id()
        )))
    }
}

impl Drop for TempIndexPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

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

fn typed_term(bytes: &[u8]) -> CoreTerm {
    CoreTerm::typed(1, bytes.to_vec())
}

fn make_var(name: &str) -> Result<Variable, TestCaseError> {
    Variable::new(name).map_err(|_| TestCaseError::fail("valid variable name rejected"))
}

proptest! {
    #[test]
    fn prop_graph_join_ir_validation_and_bounds(
        valid_cap in 1usize..=HARD_MAX_INTERMEDIATE_ROWS,
        over_offset in 1usize..=10_000usize,
        asc in any::<bool>(),
    ) {
        // Empty patterns fail closed.
        let empty_q = CoreQuery {
            patterns: Vec::new(),
            projection: Vec::new(),
            limit: Some(1),
            cursor: None,
        };
        let empty_err = GraphJoinIR::new(empty_q);
        prop_assert!(matches!(empty_err, Err(QueryError::InvalidPattern(_))));
        if let Err(err) = empty_err {
            prop_assert_eq!(err.class(), "invalid_pattern");
            prop_assert!(!format!("{err}").is_empty(), "expected the asserted condition to hold");
        }

        let var_s = make_var("s")?;
        let var_o = make_var("o")?;
        let var_unbound = make_var("unbound")?;

        let single_pat = CoreTriplePattern {
            graph: Some(LogicalGraphId::new([7u8; 32])),
            subject: Some(CoreTermPattern::Var(var_s.clone())),
            predicate: Some(CoreTermPattern::Exact(typed_term(b"p"))),
            object: Some(CoreTermPattern::Var(var_o.clone())),
        };

        // Too many patterns fail closed.
        let too_many_q = CoreQuery {
            patterns: vec![single_pat.clone(); MAX_PATTERNS + 1],
            projection: vec![var_s.clone()],
            limit: Some(1),
            cursor: None,
        };
        prop_assert!(matches!(
            GraphJoinIR::new(too_many_q),
            Err(QueryError::InvalidPattern(_))
        ));

        // Unbound projection variable fails closed.
        let unbound_proj_q = CoreQuery {
            patterns: vec![single_pat.clone()],
            projection: vec![var_unbound],
            limit: Some(1),
            cursor: None,
        };
        prop_assert!(matches!(
            GraphJoinIR::new(unbound_proj_q),
            Err(QueryError::InvalidPattern(_))
        ));

        // Valid query starts with DEFAULT_MAX_INTERMEDIATE_ROWS and no sort.
        let valid_q = CoreQuery {
            patterns: vec![single_pat],
            projection: vec![var_s, var_o],
            limit: Some(1),
            cursor: None,
        };
        let Ok(ir) = GraphJoinIR::new(valid_q) else {
            return Err(TestCaseError::fail("valid GraphJoinIR construction failed"));
        };
        prop_assert_eq!(ir.max_intermediate_rows(), DEFAULT_MAX_INTERMEDIATE_ROWS);
        prop_assert!(ir.sort().is_none());

        // Zero and above-hard-cap intermediate row limits fail closed.
        prop_assert!(matches!(
            ir.clone().with_max_intermediate_rows(0),
            Err(QueryError::InvalidPattern(_))
        ));
        prop_assert!(matches!(
            ir.clone()
                .with_max_intermediate_rows(HARD_MAX_INTERMEDIATE_ROWS.saturating_add(over_offset)),
            Err(QueryError::InvalidPattern(_))
        ));

        let Ok(bounded) = ir.clone().with_max_intermediate_rows(valid_cap) else {
            return Err(TestCaseError::fail("valid max_intermediate_rows rejected"));
        };
        prop_assert_eq!(bounded.max_intermediate_rows(), valid_cap);

        // Sort on unbound variable fails closed; sort on bound variable succeeds.
        let dir = if asc {
            SortDirection::Asc
        } else {
            SortDirection::Desc
        };
        prop_assert!(matches!(
            ir.clone().with_sort(JoinSortSpec::new("missing_var", dir)),
            Err(QueryError::InvalidPattern(_))
        ));
        let spec = JoinSortSpec::new("o", dir);
        let Ok(sorted_ir) = ir.with_sort(spec.clone()) else {
            return Err(TestCaseError::fail("valid sort variable rejected"));
        };
        prop_assert_eq!(sorted_ir.sort(), Some(&spec));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_graph_query_ir_pagination_matches_full_scan_and_cursor_binding(
        records in prop::collection::btree_set((1u8..=40u8, 0u8..=40u8), 1..=10),
        page_limit in 1usize..=4usize,
        generation in 1u64..=100u64,
    ) {
        let graph = [11u8; 32];
        let temp = TempIndexPath::new("scan");
        let Ok(index) = GraphIndex::open(&temp.0) else {
            return Err(TestCaseError::fail("failed to open GraphIndex"));
        };
        let triples: Vec<IndexedTriple> = records
            .iter()
            .enumerate()
            .map(|(idx, &(rec, obj))| IndexedTriple {
                key: AssertionKey {
                    record: [rec; 32],
                    index: u32::try_from(idx).unwrap_or(0),
                },
                graph,
                subject: b"subj".to_vec(),
                predicate: b"pred".to_vec(),
                object: vec![obj],
            })
            .collect();
        if index.rebuild(triples).is_err() {
            return Err(TestCaseError::fail("failed to rebuild GraphIndex"));
        }

        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: Some(b"subj".to_vec()),
            predicate: None,
            object: None,
        });
        let policy = TestPolicy {
            readable: true,
            generation,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        // Invalid limits fail closed.
        prop_assert_eq!(
            query.scan(&index, &policy, None, 0),
            Err(QueryError::Index(IndexError::LimitOutOfRange(0)))
        );
        prop_assert_eq!(
            query.scan(&index, &policy, None, ROW_CEILING + 1),
            Err(QueryError::Index(IndexError::LimitOutOfRange(
                ROW_CEILING + 1
            )))
        );

        let Ok(full) = query.scan(&index, &policy, None, ROW_CEILING) else {
            return Err(TestCaseError::fail("full scan failed"));
        };
        prop_assert!(full.next_cursor.is_none());

        let mut paged = Vec::new();
        let mut cursor = None;
        let mut first_cursor = None;
        let mut steps = 0usize;
        loop {
            let Ok(page) = query.scan(&index, &policy, cursor.as_deref(), page_limit) else {
                return Err(TestCaseError::fail("paged scan failed"));
            };
            prop_assert!(page.rows.len() <= page_limit);
            paged.extend(page.rows);
            if first_cursor.is_none() {
                first_cursor = page.next_cursor.clone();
            }
            cursor = page.next_cursor;
            steps += 1;
            prop_assert!(steps <= records.len() + 2);
            if cursor.is_none() {
                break;
            }
        }
        prop_assert_eq!(paged, full.rows);

        if let Some(cur) = first_cursor {
            // Authority generation bump expires cursor.
            let bumped = TestPolicy {
                readable: true,
                generation: generation.saturating_add(1),
                disclosure: DisclosureProfile::DiscloseUnauthorized,
            };
            prop_assert_eq!(
                query.scan(&index, &bumped, Some(&cur), page_limit),
                Err(QueryError::CursorExpired)
            );

            // Different query rejects cursor with CursorMismatch.
            let other = GraphQueryIR::new(Pattern {
                graph,
                subject: None,
                predicate: None,
                object: None,
            });
            prop_assert_eq!(
                other.scan(&index, &policy, Some(&cur), page_limit),
                Err(QueryError::CursorMismatch)
            );

            // Truncated cursor fails closed.
            let truncated = &cur[..cur.len() / 2];
            prop_assert_eq!(
                query.scan(&index, &policy, Some(truncated), page_limit),
                Err(QueryError::CursorMismatch)
            );
        }
    }

    #[test]
    fn prop_graph_query_ir_disclosure_profile_enforcement(
        objs in prop::collection::btree_set(1u8..=30u8, 1..=6),
    ) {
        let graph = [22u8; 32];
        let temp = TempIndexPath::new("disc");
        let Ok(index) = GraphIndex::open(&temp.0) else {
            return Err(TestCaseError::fail("failed to open GraphIndex"));
        };
        let triples: Vec<IndexedTriple> = objs
            .iter()
            .enumerate()
            .map(|(idx, &obj)| IndexedTriple {
                key: AssertionKey {
                    record: [obj; 32],
                    index: u32::try_from(idx).unwrap_or(0),
                },
                graph,
                subject: b"s".to_vec(),
                predicate: b"p".to_vec(),
                object: vec![obj],
            })
            .collect();
        if index.rebuild(triples).is_err() {
            return Err(TestCaseError::fail("failed to rebuild GraphIndex"));
        }

        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: Some(b"s".to_vec()),
            predicate: None,
            object: None,
        });

        let disclose_policy = TestPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        prop_assert_eq!(
            query.scan(&index, &disclose_policy, None, 10),
            Err(QueryError::UnauthorizedGraph)
        );

        let low_policy = TestPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let Ok(page) = query.scan(&index, &low_policy, None, 10) else {
            return Err(TestCaseError::fail(
                "LowDisclosure scan should return empty page",
            ));
        };
        prop_assert!(page.rows.is_empty());
        prop_assert!(page.next_cursor.is_none());
        prop_assert_eq!(page.cost, ScanCost::default());
    }

    #[test]
    fn prop_join_query_pagination_and_model_equivalence(
        left_edges in prop::collection::btree_set((0u8..5u8, 0u8..5u8), 1..=8),
        right_edges in prop::collection::btree_set((0u8..5u8, 0u8..5u8), 1..=8),
        page_limit in 1usize..=3usize,
    ) {
        let graph = [33u8; 32];
        let temp = TempIndexPath::new("join");
        let Ok(index) = GraphIndex::open(&temp.0) else {
            return Err(TestCaseError::fail("failed to open GraphIndex"));
        };

        let mut triples = Vec::new();
        let mut next_idx = 0u32;
        for &(x, y) in &left_edges {
            triples.push(IndexedTriple {
                key: AssertionKey {
                    record: [1u8; 32],
                    index: next_idx,
                },
                graph,
                subject: vec![x],
                predicate: b"p1".to_vec(),
                object: vec![y],
            });
            next_idx += 1;
        }
        for &(y, z) in &right_edges {
            triples.push(IndexedTriple {
                key: AssertionKey {
                    record: [2u8; 32],
                    index: next_idx,
                },
                graph,
                subject: vec![y],
                predicate: b"p2".to_vec(),
                object: vec![z],
            });
            next_idx += 1;
        }
        if index.rebuild(triples).is_err() {
            return Err(TestCaseError::fail("failed to rebuild GraphIndex"));
        }

        let policy = TestPolicy {
            readable: true,
            generation: 7,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        // Empty JoinQuery returns empty page.
        let Ok(empty_page) = JoinQuery::new(Vec::new()).execute(&index, &policy, None, page_limit)
        else {
            return Err(TestCaseError::fail("empty JoinQuery failed"));
        };
        prop_assert!(empty_page.rows.is_empty());
        prop_assert!(empty_page.next_cursor.is_none());

        let jq = JoinQuery::new(vec![
            Clause {
                graph,
                subject: Term::Var(String::from("x")),
                predicate: Term::Const(b"p1".to_vec()),
                object: Term::Var(String::from("y")),
            },
            Clause {
                graph,
                subject: Term::Var(String::from("y")),
                predicate: Term::Const(b"p2".to_vec()),
                object: Term::Var(String::from("z")),
            },
        ]);

        let mut expected: BTreeSet<JoinBinding> = BTreeSet::new();
        for &(x, y1) in &left_edges {
            for &(y2, z) in &right_edges {
                if y1 == y2 {
                    let mut b = BTreeMap::new();
                    b.insert(String::from("x"), vec![x]);
                    b.insert(String::from("y"), vec![y1]);
                    b.insert(String::from("z"), vec![z]);
                    expected.insert(b);
                }
            }
        }

        let mut observed = Vec::new();
        let mut cursor = None;
        let mut steps = 0usize;
        loop {
            let Ok(page) = jq.execute(&index, &policy, cursor.as_deref(), page_limit) else {
                return Err(TestCaseError::fail("JoinQuery::execute failed"));
            };
            prop_assert!(page.rows.len() <= page_limit);
            observed.extend(page.rows);
            cursor = page.next_cursor;
            steps += 1;
            prop_assert!(steps <= expected.len() + 2);
            if cursor.is_none() {
                break;
            }
        }

        let expected_vec: Vec<JoinBinding> = expected.into_iter().collect();
        prop_assert_eq!(observed, expected_vec);
    }

    #[test]
    fn prop_graph_join_ir_sorted_asc_desc_and_cursor_pagination(
        items in prop::collection::btree_set((1u8..=30u8, 0u8..=30u8), 2..=8),
        page_limit in 1u32..=3u32,
        generation in 1u64..=50u64,
    ) {
        let graph = [44u8; 32];
        let temp = TempIndexPath::new("sort");
        let Ok(index) = GraphIndex::open(&temp.0) else {
            return Err(TestCaseError::fail("failed to open GraphIndex"));
        };

        let pred_bytes = match canonical_term_bytes(&typed_term(b"score")) {
            Ok(b) => b,
            Err(_) => return Err(TestCaseError::fail("predicate encoding failed")),
        };

        let mut triples = Vec::new();
        for (idx, &(subj_id, score_val)) in items.iter().enumerate() {
            let subj_bytes = match canonical_term_bytes(&typed_term(&[subj_id])) {
                Ok(b) => b,
                Err(_) => return Err(TestCaseError::fail("subject encoding failed")),
            };
            let score_bytes = match canonical_term_bytes(&typed_term(&[score_val])) {
                Ok(b) => b,
                Err(_) => return Err(TestCaseError::fail("score encoding failed")),
            };
            triples.push(IndexedTriple {
                key: AssertionKey {
                    record: [subj_id; 32],
                    index: u32::try_from(idx).unwrap_or(0),
                },
                graph,
                subject: subj_bytes,
                predicate: pred_bytes.clone(),
                object: score_bytes,
            });
        }
        if index.rebuild(triples).is_err() {
            return Err(TestCaseError::fail("failed to rebuild GraphIndex"));
        }

        let var_s = make_var("s")?;
        let var_score = make_var("score")?;
        let pat = CoreTriplePattern {
            graph: Some(LogicalGraphId::new(graph)),
            subject: Some(CoreTermPattern::Var(var_s.clone())),
            predicate: Some(CoreTermPattern::Exact(typed_term(b"score"))),
            object: Some(CoreTermPattern::Var(var_score.clone())),
        };
        let policy = TestPolicy {
            readable: true,
            generation,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let mut asc_scores = Vec::new();
        let mut first_asc_cursor = None;
        let mut cur = None;
        loop {
            let q = CoreQuery {
                patterns: vec![pat.clone()],
                projection: vec![var_s.clone(), var_score.clone()],
                limit: Some(page_limit),
                cursor: cur.clone(),
            };
            let Ok(ir) = GraphJoinIR::new(q)
                .and_then(|g| g.with_sort(JoinSortSpec::new("score", SortDirection::Asc)))
            else {
                return Err(TestCaseError::fail("failed to build Asc GraphJoinIR"));
            };
            let Ok(page) = ir.execute(&index, &policy, &Profile::INITIAL) else {
                return Err(TestCaseError::fail("Asc sorted execute failed"));
            };
            for row in &page.rows {
                if let Some(score_term) = row.values.get(1) {
                    let Ok(b) = canonical_term_bytes(score_term) else {
                        return Err(TestCaseError::fail("failed to encode score term"));
                    };
                    asc_scores.push(b);
                }
            }
            if first_asc_cursor.is_none() {
                first_asc_cursor = page.next_cursor.clone();
            }
            cur = page.next_cursor;
            if cur.is_none() {
                prop_assert!(page.complete);
                break;
            }
        }

        let mut desc_scores = Vec::new();
        let mut cur = None;
        loop {
            let q = CoreQuery {
                patterns: vec![pat.clone()],
                projection: vec![var_s.clone(), var_score.clone()],
                limit: Some(page_limit),
                cursor: cur.clone(),
            };
            let Ok(ir) = GraphJoinIR::new(q)
                .and_then(|g| g.with_sort(JoinSortSpec::new("score", SortDirection::Desc)))
            else {
                return Err(TestCaseError::fail("failed to build Desc GraphJoinIR"));
            };
            let Ok(page) = ir.execute(&index, &policy, &Profile::INITIAL) else {
                return Err(TestCaseError::fail("Desc sorted execute failed"));
            };
            for row in &page.rows {
                if let Some(score_term) = row.values.get(1) {
                    let Ok(b) = canonical_term_bytes(score_term) else {
                        return Err(TestCaseError::fail("failed to encode score term"));
                    };
                    desc_scores.push(b);
                }
            }
            cur = page.next_cursor;
            if cur.is_none() {
                prop_assert!(page.complete);
                break;
            }
        }

        prop_assert_eq!(asc_scores.len(), items.len());
        prop_assert_eq!(desc_scores.len(), items.len());
        for pair in asc_scores.windows(2) {
            if let (Some(a), Some(b)) = (pair.first(), pair.get(1)) {
                prop_assert!(a <= b);
            }
        }
        for pair in desc_scores.windows(2) {
            if let (Some(a), Some(b)) = (pair.first(), pair.get(1)) {
                prop_assert!(a >= b);
            }
        }
        let mut reversed_desc = desc_scores;
        reversed_desc.reverse();
        prop_assert_eq!(asc_scores, reversed_desc);

        // Authority generation bump expires sorted cursor.
        if let Some(saved_cur) = first_asc_cursor {
            let q = CoreQuery {
                patterns: vec![pat],
                projection: vec![var_s, var_score],
                limit: Some(page_limit),
                cursor: Some(saved_cur),
            };
            let Ok(ir) = GraphJoinIR::new(q)
                .and_then(|g| g.with_sort(JoinSortSpec::new("score", SortDirection::Asc)))
            else {
                return Err(TestCaseError::fail("failed to build expiry check IR"));
            };
            let bumped = TestPolicy {
                readable: true,
                generation: generation.saturating_add(1),
                disclosure: DisclosureProfile::DiscloseUnauthorized,
            };
            prop_assert_eq!(
                ir.execute(&index, &bumped, &Profile::INITIAL),
                Err(QueryError::CursorExpired)
            );
        }
    }
}
