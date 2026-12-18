//! Single-pattern graph query IR evaluated by the ordered graph index.
//!
//! This is the first indexed evaluator slice for #21519. It keeps query
//! identity and page execution separate from the storage key layout while
//! using `GraphIndex` for bounded scans. Multi-pattern joins build on this
//! IR in a later slice.

use id_core::graph::cursor::KeysetCursorV2;
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;

use crate::graph_index::{
    Continuation, GraphIndex, IndexError, IndexedTriple, Pattern, ROW_CEILING, ScanCost,
};

const QUERY_DOMAIN: &str = "id graph query ir v1";
const SNAPSHOT_DOMAIN: &str = "id graph index snapshot v1";
const SCOPE_DOMAIN: &str = "id graph query scope v1";

/// A typed, single-pattern query lowered to the best available index order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphQueryIR {
    pattern: Pattern,
}

/// One bounded page produced by [`GraphQueryIR::scan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryPage {
    /// Matching assertions in the selected index order.
    pub rows: Vec<IndexedTriple>,
    /// Encoded authority-bound cursor when another page is available.
    pub next_cursor: Option<Vec<u8>>,
    /// Index rows read, including the look-ahead row.
    pub cost: ScanCost,
}

/// Why an indexed query could not produce a page.
#[derive(Debug)]
pub enum QueryError {
    /// The caller named a graph it cannot read.
    UnauthorizedGraph,
    /// A supplied cursor is malformed or bound to another query, index
    /// snapshot, policy generation or capability scope.
    CursorMismatch,
    /// The index changed while this page was being read.
    SnapshotChanged,
    /// The backing index failed.
    Index(IndexError),
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnauthorizedGraph => f.write_str("query names an unreadable graph"),
            Self::CursorMismatch => f.write_str("cursor does not bind to this query authority"),
            Self::SnapshotChanged => f.write_str("graph index changed during query page"),
            Self::Index(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for QueryError {}

impl From<IndexError> for QueryError {
    fn from(error: IndexError) -> Self {
        Self::Index(error)
    }
}

impl GraphQueryIR {
    /// Builds a query from one fixed-graph triple pattern.
    #[must_use]
    pub const fn new(pattern: Pattern) -> Self {
        Self { pattern }
    }

    /// The pattern this IR evaluates.
    #[must_use]
    pub const fn pattern(&self) -> &Pattern {
        &self.pattern
    }

    /// Scans one page from `index`, with a cursor bound to the query,
    /// index metadata snapshot, read-policy generation and graph scope.
    ///
    /// Under [`DisclosureProfile::LowDisclosure`], an unreadable graph
    /// behaves exactly like an empty graph and returns no rows. Under the
    /// default disclosure profile it returns [`QueryError::UnauthorizedGraph`].
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid page size, malformed or mismatched
    /// cursor, unreadable graph, changing index snapshot or index failure.
    pub fn scan(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<QueryPage, QueryError> {
        if limit == 0 || limit > ROW_CEILING {
            return Err(IndexError::LimitOutOfRange(limit).into());
        }
        let graph = LogicalGraphId::new(self.pattern.graph);
        let readable = policy.may_read(&graph);
        if !readable && policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
            return Err(QueryError::UnauthorizedGraph);
        }
        if !readable {
            return Ok(QueryPage {
                rows: Vec::new(),
                next_cursor: None,
                cost: ScanCost::default(),
            });
        }

        let before = index.state()?;
        let anchor = snapshot_anchor(before.count, &before.digest);
        let scope = scope_hash(self.pattern.graph);
        let digest = query_digest(&self.pattern);
        let policy_epoch = policy.authority_generation();
        let continuation = match after {
            Some(bytes) => {
                let cursor =
                    KeysetCursorV2::decode(bytes).map_err(|_| QueryError::CursorMismatch)?;
                if !cursor.binds_to(&digest, &anchor, policy_epoch, &scope) {
                    return Err(QueryError::CursorMismatch);
                }
                if cursor.last_key.is_empty() {
                    None
                } else {
                    Some(Continuation::from_bytes(cursor.last_key))
                }
            }
            None => None,
        };

        let page = index.scan(&self.pattern, continuation.as_ref(), limit)?;
        let after_state = index.state()?;
        if after_state != before {
            return Err(QueryError::SnapshotChanged);
        }
        let next_cursor = page.next.map(|next| {
            KeysetCursorV2 {
                query_digest: digest,
                snapshot_anchor: anchor,
                policy_epoch,
                cap_scope_hash: scope,
                last_key: next.as_bytes().to_vec(),
            }
            .encode()
        });
        Ok(QueryPage {
            rows: page.rows,
            next_cursor,
            cost: page.cost,
        })
    }
}

fn query_digest(pattern: &Pattern) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(QUERY_DOMAIN);
    hasher.update(&pattern.graph);
    for term in [&pattern.subject, &pattern.predicate, &pattern.object] {
        match term {
            Some(bytes) => {
                hasher.update(&[1]);
                hasher.update(&(bytes.len() as u64).to_be_bytes());
                hasher.update(bytes);
            }
            None => {
                hasher.update(&[0]);
            }
        };
    }
    *hasher.finalize().as_bytes()
}

fn snapshot_anchor(count: u64, digest: &[u8; 32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(SNAPSHOT_DOMAIN);
    hasher.update(&count.to_be_bytes());
    hasher.update(digest);
    *hasher.finalize().as_bytes()
}

fn scope_hash(graph: [u8; 32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(SCOPE_DOMAIN);
    hasher.update(&graph);
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
    use id_core::signed_envelope::LogicalGraphId;

    use crate::graph_index::{AssertionKey, GraphIndex, IndexError, IndexedTriple, Pattern};

    use super::{GraphQueryIR, QueryError};

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    struct Policy {
        readable: bool,
        generation: u64,
        disclosure: DisclosureProfile,
    }

    impl GraphReadPolicy for Policy {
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

    fn index_path() -> PathBuf {
        let id = NEXT_PATH.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "id-graph-query-ir-{}-{id}.redb",
            std::process::id()
        ))
    }

    fn row(record: u8, object: u8) -> IndexedTriple {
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

    /// Oracle: the GraphIndex key order is the expected single-pattern
    /// result order, and pages must concatenate to that exact result.
    #[test]
    fn scans_pages_with_a_cursor_bound_to_query_and_authority() {
        let path = index_path();
        let index = GraphIndex::open(&path).unwrap();
        index.rebuild([row(1, 1), row(2, 2)]).unwrap();
        let query = GraphQueryIR::new(Pattern {
            graph: [7; 32],
            subject: Some(b"subject".to_vec()),
            predicate: None,
            object: None,
        });
        let policy = Policy {
            readable: true,
            generation: 4,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let first = query.scan(&index, &policy, None, 1).unwrap();
        assert_eq!(first.rows, vec![row(1, 1)]);
        let cursor = first.next_cursor.expect("second row should have a page");
        let second = query.scan(&index, &policy, Some(&cursor), 1).unwrap();
        assert_eq!(second.rows, vec![row(2, 2)]);
        assert!(second.next_cursor.is_none());

        let changed_authority = Policy {
            generation: 5,
            ..policy
        };
        assert!(matches!(
            query.scan(&index, &changed_authority, Some(&cursor), 1),
            Err(QueryError::CursorMismatch)
        ));
        drop(index);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn pagination_restarts_after_same_count_snapshot_change() {
        let path = index_path();
        let index = GraphIndex::open(&path).unwrap();
        index.rebuild([row(1, 1), row(2, 2)]).unwrap();
        let query = GraphQueryIR::new(Pattern {
            graph: [7; 32],
            subject: None,
            predicate: None,
            object: None,
        });
        let policy = Policy {
            readable: true,
            generation: 4,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let original = query.scan(&index, &policy, None, 1).unwrap();
        assert_eq!(original.rows, vec![row(1, 1)]);
        let cursor = original.next_cursor.unwrap();

        // Keep the result count, query, and reader constant; only the
        // indexed contents change. Resuming would mix two snapshots.
        index.rebuild([row(1, 1), row(3, 3)]).unwrap();
        assert!(matches!(
            query.scan(&index, &policy, Some(&cursor), 1),
            Err(QueryError::CursorMismatch)
        ));
        let restarted = query.scan(&index, &policy, None, 2).unwrap();
        assert_eq!(restarted.rows, vec![row(1, 1), row(3, 3)]);
        assert!(restarted.next_cursor.is_none());
        drop(index);
        std::fs::remove_file(path).unwrap();
    }

    /// Oracle: low-disclosure policy makes a denied graph observationally
    /// identical to an empty graph, including zero index reads.
    #[test]
    fn low_disclosure_denial_is_an_empty_zero_cost_page() {
        let path = index_path();
        let index = GraphIndex::open(&path).unwrap();
        index.rebuild([row(1, 1)]).unwrap();
        let query = GraphQueryIR::new(Pattern {
            graph: [7; 32],
            subject: None,
            predicate: None,
            object: None,
        });
        let policy = Policy {
            readable: false,
            generation: 4,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let page = query.scan(&index, &policy, None, 1).unwrap();
        assert!(page.rows.is_empty());
        assert_eq!(page.cost.scanned_rows, 0);
        assert!(page.next_cursor.is_none());
        assert!(matches!(
            query.scan(&index, &policy, None, 0),
            Err(QueryError::Index(IndexError::LimitOutOfRange(0)))
        ));
        drop(index);
        std::fs::remove_file(path).unwrap();
    }
}

use std::collections::{BTreeMap, BTreeSet};

const JOIN_QUERY_DOMAIN: &str = "id graph join query ir v1";
const JOIN_SCOPE_DOMAIN: &str = "id graph join scope v1";

/// A term inside a [`Clause`]: either an unbound/bound query variable or a constant byte string.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Term {
    /// Named variable bound during join evaluation (e.g. `"person"`).
    Var(String),
    /// Fixed canonical byte string constant.
    Const(Vec<u8>),
}

/// One triple pattern clause inside a multi-pattern conjunction [`JoinQuery`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Clause {
    /// Logical graph identifier containing assertions matched by this clause.
    pub graph: [u8; 32],
    /// Subject term.
    pub subject: Term,
    /// Predicate term.
    pub predicate: Term,
    /// Object term.
    pub object: Term,
}

/// Canonical variable binding produced by [`JoinQuery::execute`].
pub type JoinBinding = BTreeMap<String, Vec<u8>>;

/// One bounded page produced by [`JoinQuery::execute`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinPage {
    /// Sorted unique variable bindings matching every clause in conjunction order.
    pub rows: Vec<JoinBinding>,
    /// Authority-bound keyset continuation cursor when further bindings exist.
    pub next_cursor: Option<Vec<u8>>,
    /// Accumulated index scan work across clauses.
    pub cost: ScanCost,
}

/// A multi-pattern conjunction query evaluated over ordered [`GraphIndex`] scans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinQuery {
    clauses: Vec<Clause>,
}

impl JoinQuery {
    /// Builds a conjunction query from an ordered list of triple clauses.
    #[must_use]
    pub const fn new(clauses: Vec<Clause>) -> Self {
        Self { clauses }
    }

    /// Returns the clauses of this join query.
    #[must_use]
    pub fn clauses(&self) -> &[Clause] {
        &self.clauses
    }

    /// Executes the conjunction join against `index` under `policy`, resuming strictly
    /// after `after` if supplied, returning at most `limit` distinct variable bindings.
    ///
    /// Every distinct graph named across all clauses is checked against `policy`.
    /// Under [`DisclosureProfile::LowDisclosure`], any unreadable graph makes the join
    /// observationally empty with zero index reads. Under [`DisclosureProfile::DiscloseUnauthorized`],
    /// it fails closed with [`QueryError::UnauthorizedGraph`].
    ///
    /// # Errors
    ///
    /// Returns [`QueryError`] if `limit` is outside `1..=ROW_CEILING`, any referenced
    /// graph is unauthorized under [`DisclosureProfile::DiscloseUnauthorized`], `after`
    /// fails verification or decoding, the index snapshot mutates mid-query, or the
    /// underlying index fails.
    pub fn execute(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<JoinPage, QueryError> {
        if limit == 0 || limit > ROW_CEILING {
            return Err(IndexError::LimitOutOfRange(limit).into());
        }
        let mut distinct_graphs = BTreeSet::new();
        for clause in &self.clauses {
            distinct_graphs.insert(clause.graph);
        }
        for graph_bytes in &distinct_graphs {
            let graph = LogicalGraphId::new(*graph_bytes);
            if !policy.may_read(&graph) {
                if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
                    return Err(QueryError::UnauthorizedGraph);
                }
                return Ok(JoinPage {
                    rows: Vec::new(),
                    next_cursor: None,
                    cost: ScanCost::default(),
                });
            }
        }
        if self.clauses.is_empty() {
            return Ok(JoinPage {
                rows: Vec::new(),
                next_cursor: None,
                cost: ScanCost::default(),
            });
        }

        let before = index.state()?;
        let anchor = snapshot_anchor(before.count, &before.digest);
        let scope = join_scope_hash(&distinct_graphs);
        let digest = join_query_digest(&self.clauses);
        let policy_epoch = policy.authority_generation();

        let last_binding: Option<JoinBinding> = match after {
            Some(bytes) => {
                let cursor =
                    KeysetCursorV2::decode(bytes).map_err(|_| QueryError::CursorMismatch)?;
                if !cursor.binds_to(&digest, &anchor, policy_epoch, &scope)
                    || cursor.last_key.is_empty()
                {
                    return Err(QueryError::CursorMismatch);
                }
                let decoded: JoinBinding = postcard::from_bytes(&cursor.last_key)
                    .map_err(|_| QueryError::CursorMismatch)?;
                Some(decoded)
            }
            None => None,
        };

        let mut results: BTreeSet<JoinBinding> = BTreeSet::new();
        let mut cost = ScanCost::default();
        let current = JoinBinding::new();
        eval_join_clauses(index, &self.clauses, &current, &mut cost, &mut results)?;

        let after_state = index.state()?;
        if after_state != before {
            return Err(QueryError::SnapshotChanged);
        }

        let filtered: Vec<JoinBinding> = match &last_binding {
            Some(bound) => results.into_iter().filter(|b| b > bound).collect(),
            None => results.into_iter().collect(),
        };

        let more = filtered.len() > limit;
        let rows: Vec<JoinBinding> = filtered.into_iter().take(limit).collect();
        let next_cursor = if more {
            match rows.last() {
                Some(last_row) => {
                    let encoded = postcard::to_allocvec(last_row)
                        .map_err(|_| QueryError::CursorMismatch)?;
                    Some(
                        KeysetCursorV2 {
                            query_digest: digest,
                            snapshot_anchor: anchor,
                            policy_epoch,
                            cap_scope_hash: scope,
                            last_key: encoded,
                        }
                        .encode(),
                    )
                }
                None => None,
            }
        } else {
            None
        };

        Ok(JoinPage {
            rows,
            next_cursor,
            cost,
        })
    }
}

fn resolve_term(term: &Term, binding: &JoinBinding) -> Option<Vec<u8>> {
    match term {
        Term::Const(bytes) => Some(bytes.clone()),
        Term::Var(name) => binding.get(name).cloned(),
    }
}

fn bind_term(term: &Term, val: &[u8], binding: &mut JoinBinding) -> bool {
    match term {
        Term::Const(expected) => expected.as_slice() == val,
        Term::Var(name) => match binding.get(name) {
            Some(existing) => existing.as_slice() == val,
            None => {
                binding.insert(name.clone(), val.to_vec());
                true
            }
        },
    }
}

fn eval_join_clauses(
    index: &GraphIndex,
    clauses: &[Clause],
    binding: &JoinBinding,
    cost: &mut ScanCost,
    out: &mut BTreeSet<JoinBinding>,
) -> Result<(), QueryError> {
    let Some((first, rest)) = clauses.split_first() else {
        out.insert(binding.clone());
        return Ok(());
    };

    let pattern = Pattern {
        graph: first.graph,
        subject: resolve_term(&first.subject, binding),
        predicate: resolve_term(&first.predicate, binding),
        object: resolve_term(&first.object, binding),
    };

    let mut cont: Option<Continuation> = None;
    loop {
        let page = index.scan(&pattern, cont.as_ref(), ROW_CEILING)?;
        cost.scanned_rows = cost.scanned_rows.saturating_add(page.cost.scanned_rows);
        cost.scanned_bytes = cost.scanned_bytes.saturating_add(page.cost.scanned_bytes);

        for triple in &page.rows {
            let mut next_binding = binding.clone();
            if bind_term(&first.subject, &triple.subject, &mut next_binding)
                && bind_term(&first.predicate, &triple.predicate, &mut next_binding)
                && bind_term(&first.object, &triple.object, &mut next_binding)
            {
                eval_join_clauses(index, rest, &next_binding, cost, out)?;
            }
        }

        match page.next {
            Some(next_cont) => cont = Some(next_cont),
            None => break,
        }
    }
    Ok(())
}

fn hash_term(hasher: &mut blake3::Hasher, term: &Term) {
    match term {
        Term::Var(name) => {
            hasher.update(&[0]);
            hasher.update(&(name.len() as u64).to_be_bytes());
            hasher.update(name.as_bytes());
        }
        Term::Const(bytes) => {
            hasher.update(&[1]);
            hasher.update(&(bytes.len() as u64).to_be_bytes());
            hasher.update(bytes);
        }
    }
}

fn join_query_digest(clauses: &[Clause]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(JOIN_QUERY_DOMAIN);
    hasher.update(&(clauses.len() as u64).to_be_bytes());
    for clause in clauses {
        hasher.update(&clause.graph);
        hash_term(&mut hasher, &clause.subject);
        hash_term(&mut hasher, &clause.predicate);
        hash_term(&mut hasher, &clause.object);
    }
    *hasher.finalize().as_bytes()
}

fn join_scope_hash(graphs: &BTreeSet<[u8; 32]>) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(JOIN_SCOPE_DOMAIN);
    hasher.update(&(graphs.len() as u64).to_be_bytes());
    for graph in graphs {
        hasher.update(graph);
    }
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod join_tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
    use id_core::signed_envelope::LogicalGraphId;
    use proptest::prelude::*;

    use crate::graph_index::{AssertionKey, GraphIndex, IndexedTriple};

    use super::{Clause, JoinBinding, JoinQuery, QueryError, Term};

    static NEXT_JOIN_PATH: AtomicU64 = AtomicU64::new(0);

    struct SetPolicy {
        allowed: BTreeSet<[u8; 32]>,
        generation: u64,
        disclosure: DisclosureProfile,
    }

    impl GraphReadPolicy for SetPolicy {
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

    fn join_index_path() -> PathBuf {
        let id = NEXT_JOIN_PATH.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "id-graph-join-ir-{}-{id}.redb",
            std::process::id()
        ))
    }

    fn triple(rec: u8, idx: u32, graph: [u8; 32], s: &[u8], p: &[u8], o: &[u8]) -> IndexedTriple {
        IndexedTriple {
            key: AssertionKey {
                record: [rec; 32],
                index: idx,
            },
            graph,
            subject: s.to_vec(),
            predicate: p.to_vec(),
            object: o.to_vec(),
        }
    }

    /// Reference oracle: brute-force Cartesian product + unification over in-memory triples.
    fn brute_force_join(triples: &[IndexedTriple], clauses: &[Clause]) -> BTreeSet<JoinBinding> {
        let mut results = BTreeSet::new();
        fn step(
            triples: &[IndexedTriple],
            clauses: &[Clause],
            current: &JoinBinding,
            out: &mut BTreeSet<JoinBinding>,
        ) {
            let Some((first, rest)) = clauses.split_first() else {
                out.insert(current.clone());
                return;
            };
            for t in triples {
                if t.graph != first.graph {
                    continue;
                }
                let mut next = current.clone();
                if super::bind_term(&first.subject, &t.subject, &mut next)
                    && super::bind_term(&first.predicate, &t.predicate, &mut next)
                    && super::bind_term(&first.object, &t.object, &mut next)
                {
                    step(triples, rest, &next, out);
                }
            }
        }
        step(triples, clauses, &BTreeMap::new(), &mut results);
        results
    }

    #[test]
    fn join_executes_two_hop_cross_graph_and_enforces_multi_graph_policy() {
        let g1 = [1u8; 32];
        let g2 = [2u8; 32];
        let triples = vec![
            triple(1, 0, g1, b"alice", b"knows", b"bob"),
            triple(2, 0, g1, b"alice", b"knows", b"carol"),
            triple(3, 0, g2, b"bob", b"city", b"nyc"),
            triple(4, 0, g2, b"carol", b"city", b"sf"),
        ];
        let path = join_index_path();
        let index = GraphIndex::open(&path).unwrap();
        index.rebuild(triples.clone()).unwrap();

        let query = JoinQuery::new(vec![
            Clause {
                graph: g1,
                subject: Term::Const(b"alice".to_vec()),
                predicate: Term::Const(b"knows".to_vec()),
                object: Term::Var("friend".into()),
            },
            Clause {
                graph: g2,
                subject: Term::Var("friend".into()),
                predicate: Term::Const(b"city".to_vec()),
                object: Term::Var("city".into()),
            },
        ]);

        let full_policy = SetPolicy {
            allowed: BTreeSet::from([g1, g2]),
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let p1 = query.execute(&index, &full_policy, None, 1).unwrap();
        assert_eq!(p1.rows.len(), 1);
        let cur = p1.next_cursor.expect("second page expected");
        let p2 = query.execute(&index, &full_policy, Some(&cur), 1).unwrap();
        assert_eq!(p2.rows.len(), 1);
        assert!(p2.next_cursor.is_none());

        let combined: BTreeSet<JoinBinding> = p1.rows.into_iter().chain(p2.rows).collect();
        assert_eq!(combined, brute_force_join(&triples, query.clauses()));

        // Partial authorization must fail closed (or hide under LowDisclosure)
        let partial_disclose = SetPolicy {
            allowed: BTreeSet::from([g1]),
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        assert!(matches!(
            query.execute(&index, &partial_disclose, None, 10),
            Err(QueryError::UnauthorizedGraph)
        ));

        let partial_low = SetPolicy {
            allowed: BTreeSet::from([g1]),
            generation: 1,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let hidden = query.execute(&index, &partial_low, None, 10).unwrap();
        assert!(hidden.rows.is_empty());
        assert_eq!(hidden.cost.scanned_rows, 0);

        drop(index);
        std::fs::remove_file(path).unwrap();
    }

    proptest! {
        /// Oracle: paginating `JoinQuery::execute` across any small triple graph and 2-clause
        /// join equals brute-force Cartesian unification in canonical sorted order.
        #[test]
        fn join_query_matches_cartesian_oracle(
            raw_triples in prop::collection::vec((0u8..2, 0u8..4, 0u8..3, 0u8..4), 1..14),
            c1_g in 0u8..2,
            c2_g in 0u8..2,
            p1 in 0u8..3,
            p2 in 0u8..3,
            page_size in 1usize..4,
        ) {
            let mut triples = Vec::new();
            for (idx, (g, s, p, o)) in raw_triples.into_iter().enumerate() {
                triples.push(triple(
                    (idx as u8).saturating_add(1),
                    0,
                    [g; 32],
                    &[b'a' + s],
                    &[b'p' + p],
                    &[b'a' + o],
                ));
            }
            let path = join_index_path();
            let index = GraphIndex::open(&path).unwrap();
            index.rebuild(triples.clone()).unwrap();

            let query = JoinQuery::new(vec![
                Clause {
                    graph: [c1_g; 32],
                    subject: Term::Var("x".into()),
                    predicate: Term::Const(vec![b'p' + p1]),
                    object: Term::Var("y".into()),
                },
                Clause {
                    graph: [c2_g; 32],
                    subject: Term::Var("y".into()),
                    predicate: Term::Const(vec![b'p' + p2]),
                    object: Term::Var("z".into()),
                },
            ]);
            let policy = SetPolicy {
                allowed: BTreeSet::from([[0u8; 32], [1u8; 32]]),
                generation: 9,
                disclosure: DisclosureProfile::DiscloseUnauthorized,
            };

            let mut collected = BTreeSet::new();
            let mut cursor: Option<Vec<u8>> = None;
            loop {
                let page = query
                    .execute(&index, &policy, cursor.as_deref(), page_size)
                    .unwrap();
                for row in page.rows {
                    let inserted = collected.insert(row);
                    prop_assert!(inserted, "duplicate binding across join pages");
                }
                match page.next_cursor {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }
            prop_assert_eq!(collected, brute_force_join(&triples, query.clauses()));
            drop(index);
            let _ = std::fs::remove_file(path);
        }
    }
}

