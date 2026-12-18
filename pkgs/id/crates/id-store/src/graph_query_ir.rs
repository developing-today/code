//! Indexed graph query IR evaluated by [`GraphIndex`] and [`GraphReadSession`].
//!
//! Covers single-pattern scans ([`GraphQueryIR`]), multi-pattern conjunctive joins
//! ([`GraphJoinIR`] with `O(page)` tight-prefix DFS and [`KeysetCursorV2`] / [`Cursor`]
//! keyset seeking), legacy [`JoinQuery`] compatibility, [`TriplePatternSource`] adapters,
//! Datalog evaluation ([`evaluate_datalog`]), and secondary covering index queries
//! ([`TypeTimeQuery`], [`AuthorSeqQuery`], [`Willow3dQuery`]).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use id_core::graph::cursor::{AssertionRef, Cursor, CursorError, Frontier, KeysetCursorV2};
use id_core::graph::datalog::{DatalogError, DatalogLimits, Evaluation, Program, compile, evaluate_with_source};
use id_core::graph::query::{
    ByteTriplePattern, DisclosureProfile, GraphReadPolicy, MAX_PATTERNS, Matched, PatternScanPage,
    Profile, Query as CoreQuery, QueryError as CoreQueryError, QueryPage as CoreQueryPage,
    Row as CoreRow, StoredAssertion, TermPattern as CoreTermPattern, TriplePattern as CoreTriplePattern,
    TriplePatternSource, canonical_term_bytes, fold_frontiers, hash_profile_from_tag,
    scope_hash as core_scope_hash,
};
use id_core::graph::term::{Term as CoreTerm, Triple as CoreTriple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

use crate::graph_index::{
    AssertionKey, AuthorSeqEntry, Continuation, GraphIndex, GraphReadSession, IndexError,
    IndexedTriple, Pattern, ROW_CEILING, ScanCost, TypeTimeEntry, Willow3dEntry, plan, row_key,
};

const QUERY_DOMAIN: &str = "id graph query ir v1";
const SNAPSHOT_DOMAIN: &str = "id graph index snapshot v1";
const GRAPH_FRONTIER_DOMAIN: &str = "id graph index graph frontier v1";
const SCOPE_DOMAIN: &str = "id graph query scope v1";
const JOIN_QUERY_DOMAIN: &str = "id graph join query ir v1";
const JOIN_SCOPE_DOMAIN: &str = "id graph join scope v1";
const TYPE_TIME_DOMAIN: &str = "id graph type time ir v1";
const AUTHOR_SEQ_DOMAIN: &str = "id graph author seq ir v1";
const WILLOW_3D_DOMAIN: &str = "id graph willow 3d ir v1";

const SOURCE_SEEK_EXCLUDED: u8 = 0;
const SOURCE_SEEK_INCLUDED: u8 = 1;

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryError {
    /// The caller named a graph it cannot read.
    UnauthorizedGraph,
    /// The cursor belongs to another snapshot, authority generation, or capability scope.
    CursorExpired,
    /// A supplied cursor is malformed or bound to another query or unresolvable assertion.
    CursorMismatch,
    /// The index changed while this page was being read.
    SnapshotChanged,
    /// Evaluation ran past the step budget.
    BudgetExceeded {
        /// Index rows examined before stopping.
        scanned: u64,
    },
    /// The query or pattern shape is invalid.
    InvalidPattern(&'static str),
    /// A term or assertion payload could not be encoded or decoded.
    InvalidTermEncoding,
    /// The backing index failed.
    Index(IndexError),
}

impl QueryError {
    /// Stable machine-readable failure class.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::UnauthorizedGraph => "unauthorized_graph",
            Self::CursorExpired => "cursor_expired",
            Self::CursorMismatch => "cursor_mismatch",
            Self::SnapshotChanged => "snapshot_changed",
            Self::BudgetExceeded { .. } => "budget_exceeded",
            Self::InvalidPattern(_) => "invalid_pattern",
            Self::InvalidTermEncoding => "invalid_term_encoding",
            Self::Index(e) => e.class(),
        }
    }
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnauthorizedGraph => f.write_str("query names an unreadable graph"),
            Self::CursorExpired => {
                f.write_str("cursor belongs to another snapshot, epoch, or capability scope")
            }
            Self::CursorMismatch => f.write_str("cursor does not bind to this query"),
            Self::SnapshotChanged => f.write_str("graph index changed during query page"),
            Self::BudgetExceeded { scanned } => {
                write!(f, "query stopped after {scanned} steps, over budget")
            }
            Self::InvalidPattern(why) => write!(f, "invalid query pattern: {why}"),
            Self::InvalidTermEncoding => f.write_str("term bytes failed canonical CBOR codec"),
            Self::Index(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for QueryError {}

impl From<IndexError> for QueryError {
    fn from(error: IndexError) -> Self {
        match error {
            IndexError::CursorMismatch => Self::CursorMismatch,
            other => Self::Index(other),
        }
    }
}

impl From<CursorError> for QueryError {
    fn from(error: CursorError) -> Self {
        match error {
            CursorError::Expired => Self::CursorExpired,
            CursorError::Mismatch => Self::CursorMismatch,
        }
    }
}

impl From<CoreQueryError> for QueryError {
    fn from(error: CoreQueryError) -> Self {
        match error {
            CoreQueryError::InvalidPattern(why) => Self::InvalidPattern(why),
            CoreQueryError::UnauthorizedGraph => Self::UnauthorizedGraph,
            CoreQueryError::CursorExpired => Self::CursorExpired,
            CoreQueryError::CursorMismatch => Self::CursorMismatch,
            CoreQueryError::BudgetExceeded { scanned } => Self::BudgetExceeded { scanned },
        }
    }
}

fn readable_snapshot_anchor(
    session: &GraphReadSession<'_>,
    readable: &[[u8; 32]],
) -> Result<[u8; 32], QueryError> {
    let mut hasher = blake3::Hasher::new_derive_key(SNAPSHOT_DOMAIN);
    for graph in readable {
        if let Some(gf) = session.per_graph_frontier(graph)?
            && gf.count > 0
        {
            hasher.update(graph);
            hasher.update(&gf.count.to_be_bytes());
            hasher.update(&gf.digest);
            hasher.update(&gf.graph_epoch.to_be_bytes());
        }
    }
    Ok(*hasher.finalize().as_bytes())
}

fn readable_core_frontier(
    session: &GraphReadSession<'_>,
    readable: &[[u8; 32]],
) -> Result<Frontier, QueryError> {
    let mut pairs = Vec::with_capacity(readable.len());
    for graph in readable {
        if let Some(gf) = session.per_graph_frontier(graph)?
            && gf.count > 0
        {
            let mut gh = blake3::Hasher::new_derive_key(GRAPH_FRONTIER_DOMAIN);
            gh.update(graph);
            gh.update(&gf.count.to_be_bytes());
            gh.update(&gf.digest);
            gh.update(&gf.graph_epoch.to_be_bytes());
            pairs.push((*graph, *gh.finalize().as_bytes()));
        }
    }
    Ok(fold_frontiers(pairs.iter().map(|(g, d)| (g, d))))
}

fn single_scope_hash(readable: &[[u8; 32]]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(SCOPE_DOMAIN);
    hasher.update(&(readable.len() as u64).to_be_bytes());
    for g in readable {
        hasher.update(g);
    }
    *hasher.finalize().as_bytes()
}

fn check_keyset_v2_cursor(
    bytes: &[u8],
    query_digest: &[u8; 32],
    snapshot_anchor: &[u8; 32],
    policy_epoch: u64,
    cap_scope_hash: &[u8; 32],
) -> Result<KeysetCursorV2, QueryError> {
    let cursor = KeysetCursorV2::decode(bytes).map_err(|_| QueryError::CursorMismatch)?;
    if &cursor.query_digest != query_digest {
        return Err(QueryError::CursorMismatch);
    }
    if &cursor.snapshot_anchor != snapshot_anchor
        || cursor.policy_epoch != policy_epoch
        || &cursor.cap_scope_hash != cap_scope_hash
    {
        return Err(QueryError::CursorExpired);
    }
    Ok(cursor)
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
    /// readable per-graph frontier snapshot, read-policy generation, and readable scope.
    ///
    /// Under [`DisclosureProfile::LowDisclosure`], an unreadable graph
    /// behaves identically to an empty readable graph (including cursor checks)
    /// and performs zero index reads for the pattern itself.
    ///
    /// # Errors
    ///
    /// Returns [`QueryError`] on invalid limit, unauthorized graph under
    /// [`DisclosureProfile::DiscloseUnauthorized`], mismatched or expired cursor,
    /// or index failure.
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
        let readable_target = policy.may_read(&graph);
        if !readable_target && policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized
        {
            return Err(QueryError::UnauthorizedGraph);
        }

        let session = index.open_read_session()?;
        let readable_graphs = session.readable_graphs(policy)?;
        let anchor = readable_snapshot_anchor(&session, &readable_graphs)?;
        let scope = single_scope_hash(&readable_graphs);
        let digest = query_digest(&self.pattern);
        let policy_epoch = policy.authority_generation();

        let continuation = match after {
            Some(bytes) => {
                let cursor =
                    check_keyset_v2_cursor(bytes, &digest, &anchor, policy_epoch, &scope)?;
                if cursor.last_key.is_empty() {
                    None
                } else {
                    Some(Continuation::from_bytes(cursor.last_key))
                }
            }
            None => None,
        };

        if !readable_target {
            return Ok(QueryPage {
                rows: Vec::new(),
                next_cursor: None,
                cost: ScanCost::default(),
            });
        }

        let page = index.scan(&self.pattern, continuation.as_ref(), limit)?;
        let after_session = index.open_read_session()?;
        let after_anchor = readable_snapshot_anchor(&after_session, &readable_graphs)?;
        if after_anchor != anchor || after_session.epoch() != session.epoch() {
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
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
            Err(QueryError::CursorExpired)
        ));
        let other_query = GraphQueryIR::new(Pattern {
            graph: [7; 32],
            subject: None,
            predicate: None,
            object: None,
        });
        assert!(matches!(
            other_query.scan(&index, &policy, Some(&cursor), 1),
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
        // indexed contents change. Resuming fails closed as CursorExpired.
        index.rebuild([row(1, 1), row(3, 3)]).unwrap();
        assert!(matches!(
            query.scan(&index, &policy, Some(&cursor), 1),
            Err(QueryError::CursorExpired)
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

        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<Willow3dPage, QueryError> {
        let mut h = blake3::Hasher::new_derive_key(WILLOW_3D_DOMAIN);
        h.update(&self.namespace_id);
        match self.subspace_id {
            Some(sub) => { h.update(&[1]); h.update(&sub); }
            None => { h.update(&[0]); }
        }
        match &self.path_prefix {
            Some(p) => { h.update(&[1]); h.update(&(p.len() as u64).to_be_bytes()); h.update(p); }
            None => { h.update(&[0]); }
        }
        let (rows, next_cursor, cost) = execute_secondary_query(
            index,
            policy,
            self.namespace_id,
            *h.finalize().as_bytes(),
            after,
            limit,
            |s, a| s.scan_willow_3d(self.namespace_id, self.subspace_id, self.path_prefix.as_deref(), a, limit),
        )?;
        Ok(Willow3dPage { rows, next_cursor, cost })
    }
}

// ---------------------------------------------------------------------------
// Legacy compatibility JoinQuery (#27695)
// ---------------------------------------------------------------------------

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
    /// # Errors
    ///
    /// Returns [`QueryError`] if `limit` is outside `1..=ROW_CEILING`, any referenced
    /// graph is unauthorized under [`DisclosureProfile::DiscloseUnauthorized`], `after`
    /// fails verification or decoding, or the underlying index fails.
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
        let mut all_readable = true;
        for graph_bytes in &distinct_graphs {
            if !policy.may_read(&LogicalGraphId::new(*graph_bytes)) {
                if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
                    return Err(QueryError::UnauthorizedGraph);
                }
                all_readable = false;
            }
        }

        let session = index.open_read_session()?;
        let readable = session.readable_graphs(policy)?;
        let anchor = readable_snapshot_anchor(&session, &readable)?;
        let scope = join_scope_hash(&readable);
        let digest = join_query_digest(&self.clauses);
        let policy_epoch = policy.authority_generation();

        let last_binding: Option<JoinBinding> = match after {
            Some(bytes) => {
                let cursor =
                    check_keyset_v2_cursor(bytes, &digest, &anchor, policy_epoch, &scope)?;
                if cursor.last_key.is_empty() {
                    return Err(QueryError::CursorMismatch);
                }
                let decoded: JoinBinding = postcard::from_bytes(&cursor.last_key)
                    .map_err(|_| QueryError::CursorMismatch)?;
                Some(decoded)
            }
            None => None,
        };

        if !all_readable || self.clauses.is_empty() {
            return Ok(JoinPage {
                rows: Vec::new(),
                next_cursor: None,
                cost: ScanCost::default(),
            });
        }

        let mut results: BTreeSet<JoinBinding> = BTreeSet::new();
        let mut cost = ScanCost::default();
        let current = JoinBinding::new();
        eval_join_clauses(&session, &self.clauses, &current, &mut cost, &mut results)?;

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
    session: &GraphReadSession<'_>,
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
    let (order, prefix) = plan(&pattern);
    let mut last_key: Option<Vec<u8>> = None;

    loop {
        let lower = match &last_key {
            Some(k) => Bound::Excluded(k.as_slice()),
            None => Bound::Included(prefix.as_slice()),
        };
        let (pairs, more, page_cost) = session.seek_after(order, &prefix, lower, ROW_CEILING)?;
        cost.scanned_rows = cost.scanned_rows.saturating_add(page_cost.scanned_rows);
        cost.scanned_bytes = cost.scanned_bytes.saturating_add(page_cost.scanned_bytes);
        let tail = pairs.last().map(|(k, _)| k.clone());

        for (_, triple) in pairs {
            let mut next_binding = binding.clone();
            if bind_term(&first.subject, &triple.subject, &mut next_binding)
                && bind_term(&first.predicate, &triple.predicate, &mut next_binding)
                && bind_term(&first.object, &triple.object, &mut next_binding)
            {
                eval_join_clauses(session, rest, &next_binding, cost, out)?;
            }
        }

        if !more {
            break;
        }
        last_key = tail;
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

fn join_scope_hash(graphs: &[[u8; 32]]) -> [u8; 32] {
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
// ---------------------------------------------------------------------------
// Multi-pattern conjunctive GraphJoinIR (O(page) tight-prefix DFS)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct CompiledJoinPattern {
    graph: Option<[u8; 32]>,
    subject: Option<Result<Vec<u8>, String>>,
    predicate: Option<Result<Vec<u8>, String>>,
    object: Option<Result<Vec<u8>, String>>,
}

/// Multi-pattern conjunctive query lowered onto `GraphIndex` `SPO`/`POS`/`OSP` scans
/// with `O(page)` tight-prefix DFS and `id-core` keyset [`Cursor`] seeking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphJoinIR {
    query: CoreQuery,
}

impl GraphJoinIR {
    /// Validates and wraps a conjunctive [`id_core::graph::query::Query`].
    ///
    /// # Errors
    ///
    /// [`QueryError::InvalidPattern`] on empty/oversized patterns or unbound projections.
    pub fn new(query: CoreQuery) -> Result<Self, QueryError> {
        if query.patterns.is_empty() { return Err(QueryError::InvalidPattern("a query needs a pattern")); }
        if query.patterns.len() > MAX_PATTERNS { return Err(QueryError::InvalidPattern("too many patterns")); }
        if !query.projection.iter().all(|v| query.mentions(v)) {
            return Err(QueryError::InvalidPattern("projected variable is not in any pattern"));
        }
        Ok(Self { query })
    }

    /// Underlying [`id_core::graph::query::Query`].
    #[must_use]
    pub const fn query(&self) -> &CoreQuery { &self.query }

    /// Executes one bounded page against `index` under `policy` and `profile`.
    ///
    /// # Errors
    ///
    /// [`QueryError`] on invalid limits, unauthorized graphs, expired/mismatched cursors,
    /// step-budget exceedance, or term/index failure.
    pub fn execute(&self, index: &GraphIndex, policy: &dyn GraphReadPolicy, profile: &Profile) -> Result<CoreQueryPage, QueryError> {
        let limit_u32 = self.query.limit.unwrap_or(profile.page_default);
        if limit_u32 == 0 || limit_u32 > profile.row_ceiling {
            return Err(QueryError::InvalidPattern("limit must be 1 to the profile's row ceiling"));
        }
        let limit = usize::try_from(limit_u32).unwrap_or(ROW_CEILING);
        if limit > ROW_CEILING { return Err(IndexError::LimitOutOfRange(limit).into()); }
        if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized
            && self.query.patterns.iter().filter_map(|p| p.graph).any(|g| !policy.may_read(&g))
        {
            return Err(QueryError::UnauthorizedGraph);
        }

        let compiled = self.query.patterns.iter().map(compile_join_pattern).collect::<Result<Vec<_>, _>>()?;
        let proj: Vec<String> = self.query.projection.iter().map(|v| v.name().to_owned()).collect();
        let session = index.open_read_session()?;
        let readable = session.readable_graphs(policy)?;
        let frontier = readable_core_frontier(&session, &readable)?;
        let scope = core_scope_hash(&readable);
        let digest = self.query.digest();
        let policy_epoch = policy.authority_generation();

        let resume_bounds: Option<Vec<([u8; 32], Vec<u8>)>> = match &self.query.cursor {
            Some(cursor) => {
                let refs = cursor.resume_keyset(frontier, digest, policy_epoch, scope)?;
                if refs.len() != compiled.len() { return Err(QueryError::CursorMismatch); }
                let (mut bounds, mut check_b) = (Vec::with_capacity(refs.len()), BTreeMap::new());
                for (idx, aref) in refs.iter().enumerate() {
                    if hash_profile_from_tag(aref.tag).is_none() || readable.binary_search(&aref.graph).is_err() {
                        return Err(QueryError::CursorMismatch);
                    }
                    let Some(triple) = session.lookup_assertion(&aref.graph, AssertionKey { record: aref.digest, index: aref.index })? else {
                        return Err(QueryError::CursorMismatch);
                    };
                    let (order, _) = plan(&pattern_for(&compiled[idx], triple.graph, &check_b));
                    if !bind_join_pattern(&compiled[idx], &triple, &mut check_b) { return Err(QueryError::CursorMismatch); }
                    bounds.push((triple.graph, row_key(&triple, order)));
                }
                Some(bounds)
            }
            None => None,
        };

        let (mut rows, mut chosen, mut cost) = (Vec::with_capacity((limit + 1).min(128)), Vec::with_capacity(compiled.len()), ScanCost::default());
        let mut last_refs: Vec<Vec<AssertionRef>> = Vec::with_capacity((limit + 1).min(128));
        let _ = dfs_join(&session, &compiled, &proj, &readable, policy, resume_bounds.as_deref(), 0, resume_bounds.is_some(), &BTreeMap::new(), &mut chosen, &mut rows, &mut last_refs, limit, profile.max_steps, &mut cost)?;
        let more = rows.len() > limit;
        if more { rows.truncate(limit); last_refs.truncate(limit); }
        let next_cursor = if more {
            last_refs.last().map(|refs| Cursor::keyset(frontier, digest, policy_epoch, scope, refs))
        } else { None };
        Ok(CoreQueryPage {
            complete: !more,
            cost: id_core::graph::query::Cost { scanned: cost.scanned_rows, returned: u32::try_from(rows.len()).unwrap_or(u32::MAX) },
            rows,
            next_cursor,
            snapshot: frontier,
        })
    }
}

fn compile_join_pattern(p: &CoreTriplePattern) -> Result<CompiledJoinPattern, QueryError> {
    let conv = |pos: Option<&CoreTermPattern>| -> Result<Option<Result<Vec<u8>, String>>, QueryError> {
        Ok(match pos {
            None => None,
            Some(CoreTermPattern::Exact(t)) => Some(Ok(canonical_term_bytes(t)?)),
            Some(CoreTermPattern::Var(v)) => Some(Err(v.name().to_owned())),
        })
    };
    Ok(CompiledJoinPattern {
        graph: p.graph.map(|g| *g.as_bytes()),
        subject: conv(p.subject.as_ref())?,
        predicate: conv(p.predicate.as_ref())?,
        object: conv(p.object.as_ref())?,
    })
}

fn pattern_for(jp: &CompiledJoinPattern, graph: [u8; 32], b: &BTreeMap<String, Vec<u8>>) -> Pattern {
    let res = |pos: Option<&Result<Vec<u8>, String>>| -> Option<Vec<u8>> {
        match pos { None => None, Some(Ok(bytes)) => Some(bytes.clone()), Some(Err(name)) => b.get(name).cloned() }
    };
    Pattern { graph, subject: res(jp.subject.as_ref()), predicate: res(jp.predicate.as_ref()), object: res(jp.object.as_ref()) }
}

fn bind_join_pos(pos: Option<&Result<Vec<u8>, String>>, val: &[u8], b: &mut BTreeMap<String, Vec<u8>>) -> bool {
    match pos {
        None => true,
        Some(Ok(e)) => e.as_slice() == val,
        Some(Err(n)) => match b.get(n) { Some(ex) => ex.as_slice() == val, None => { b.insert(n.clone(), val.to_vec()); true } },
    }
}

fn bind_join_pattern(jp: &CompiledJoinPattern, t: &IndexedTriple, b: &mut BTreeMap<String, Vec<u8>>) -> bool {
    jp.graph.is_none_or(|g| g == t.graph)
        && bind_join_pos(jp.subject.as_ref(), &t.subject, b)
        && bind_join_pos(jp.predicate.as_ref(), &t.predicate, b)
        && bind_join_pos(jp.object.as_ref(), &t.object, b)
}

#[allow(clippy::too_many_arguments)]
fn dfs_join(
    session: &GraphReadSession<'_>, patterns: &[CompiledJoinPattern], projection: &[String],
    readable: &[[u8; 32]], policy: &dyn GraphReadPolicy, resume_bounds: Option<&[([u8; 32], Vec<u8>)]>,
    depth: usize, tight: bool, bindings: &BTreeMap<String, Vec<u8>>, chosen: &mut Vec<IndexedTriple>,
    out: &mut Vec<CoreRow>, out_refs: &mut Vec<Vec<AssertionRef>>, limit: usize, max_steps: u64, cost: &mut ScanCost,
) -> Result<bool, QueryError> {
    if depth == patterns.len() {
        let values = projection.iter().map(|n| CoreTerm::from_bytes(&bindings[n]).map_err(|_| QueryError::InvalidTermEncoding)).collect::<Result<Vec<_>, _>>()?;
        let matched = chosen.iter().map(|t| Matched {
            record: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, t.key.record)),
            index: t.key.index,
            source_record: None,
        }).collect();
        let refs = chosen.iter().map(|t| AssertionRef { graph: t.graph, tag: HashProfile::RawBlake3_256.tag(), digest: t.key.record, index: t.key.index }).collect();
        out.push(CoreRow { values, matched });
        out_refs.push(refs);
        return Ok(out.len() > limit);
    }
    let pattern = &patterns[depth];
    let single;
    let graphs: &[[u8; 32]] = match pattern.graph {
        Some(g) => { if !policy.may_read(&LogicalGraphId::new(g)) { return Ok(false); } single = [g]; &single[..] }
        None => readable,
    };
    if graphs.is_empty() { return Ok(false); }
    let bound = if tight { resume_bounds.map(|b| &b[depth]) } else { None };
    let start_idx = bound.map_or(0, |(bg, _)| graphs.binary_search(bg).unwrap_or_else(|i| i));
    let is_last = depth + 1 == patterns.len();

    for &graph in &graphs[start_idx..] {
        let (order, prefix) = plan(&pattern_for(pattern, graph, bindings));
        let bound_key = bound.filter(|(bg, _)| *bg == graph).map(|(_, k)| k.as_slice());
        let (mut next_start, mut first_chunk) = (None::<Vec<u8>>, true);
        loop {
            let lower = if let Some(ref lk) = next_start { Bound::Excluded(lk.as_slice()) }
                else if first_chunk && let Some(bk) = bound_key { if is_last { Bound::Excluded(bk) } else { Bound::Included(bk) } }
                else { Bound::Included(prefix.as_slice()) };
            first_chunk = false;
            let rem = max_steps.saturating_sub(cost.scanned_rows);
            let chunk_limit = if is_last {
                (limit + 1).saturating_sub(out.len()).min(usize::try_from(rem.saturating_add(1)).unwrap_or(256)).clamp(1, 256)
            } else { usize::try_from(rem.saturating_add(1).clamp(1, 256)).unwrap_or(256) };
            let (pairs, more, _) = session.seek_after(order, &prefix, lower, chunk_limit)?;
            let last_key = pairs.last().map(|(k, _)| k.clone());
            for (raw_key, triple) in pairs {
                cost.scanned_rows += 1;
                cost.scanned_bytes += raw_key.len() as u64;
                if cost.scanned_rows > max_steps { return Err(QueryError::BudgetExceeded { scanned: cost.scanned_rows }); }
                let mut next_b = bindings.clone();
                if bind_join_pattern(pattern, &triple, &mut next_b) {
                    let child_tight = bound_key == Some(raw_key.as_slice());
                    chosen.push(triple);
                    let done = dfs_join(session, patterns, projection, readable, policy, resume_bounds, depth + 1, child_tight, &next_b, chosen, out, out_refs, limit, max_steps, cost)?;
                    chosen.pop();
                    if done { return Ok(true); }
                }
            }
            if !more { break; }
            cost.scanned_rows += 1;
            if cost.scanned_rows > max_steps { return Err(QueryError::BudgetExceeded { scanned: cost.scanned_rows }); }
            next_start = last_key;
        }
    }
    Ok(false)
}

/// Evaluates an [`id_core::graph::query::Query`] directly over [`GraphIndex`] using
/// `O(page)` tight-prefix DFS and `CoreKeysetV3` cursors.
///
/// # Errors
///
/// See [`GraphJoinIR::execute`].
pub fn run_core_query(query: &CoreQuery, index: &GraphIndex, policy: &dyn GraphReadPolicy, profile: &Profile) -> Result<CoreQueryPage, QueryError> {
    GraphJoinIR::new(query.clone())?.execute(index, policy, profile)
}

fn indexed_to_stored(t: &IndexedTriple) -> Result<StoredAssertion, CoreQueryError> {
    Ok(StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, t.key.record)),
        index: t.key.index,
        graph: LogicalGraphId::new(t.graph),
        triple: CoreTriple::new(
            CoreTerm::from_bytes(&t.subject).map_err(|_| CoreQueryError::InvalidPattern("bad subject CBOR"))?,
            CoreTerm::from_bytes(&t.predicate).map_err(|_| CoreQueryError::InvalidPattern("bad predicate CBOR"))?,
            CoreTerm::from_bytes(&t.object).map_err(|_| CoreQueryError::InvalidPattern("bad object CBOR"))?,
        ),
        source_record: None,
    })
}

fn encode_source_seek(mode: u8, graph: [u8; 32], key: &[u8]) -> Vec<u8> {
    [&[mode][..], &graph[..], key].concat()
}

fn decode_source_seek(bytes: &[u8]) -> Result<(bool, [u8; 32], &[u8]), CoreQueryError> {
    if bytes.len() < 33 || bytes[0] > 1 { return Err(CoreQueryError::CursorMismatch); }
    Ok((bytes[0] == SOURCE_SEEK_INCLUDED, bytes[1..33].try_into().map_err(|_| CoreQueryError::CursorMismatch)?, &bytes[33..]))
}

fn session_scoped_graphs(session: &GraphReadSession<'_>, graph: Option<[u8; 32]>, policy: &dyn GraphReadPolicy) -> Result<Vec<[u8; 32]>, CoreQueryError> {
    match graph {
        Some(g) if !policy.may_read(&LogicalGraphId::new(g)) => {
            if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized { return Err(CoreQueryError::UnauthorizedGraph); }
            Ok(Vec::new())
        }
        Some(g) => Ok(vec![g]),
        None => TriplePatternSource::readable_graphs(session, policy),
    }
}

impl TriplePatternSource for GraphReadSession<'_> {
    fn readable_graphs(&self, policy: &dyn GraphReadPolicy) -> Result<Vec<[u8; 32]>, CoreQueryError> {
        self.readable_graphs(policy).map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))
    }
    fn visible_frontier(&self, policy: &dyn GraphReadPolicy) -> Result<Frontier, CoreQueryError> {
        let readable = self.readable_graphs(policy)?;
        readable_core_frontier(self, &readable).map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))
    }
    fn scan_pattern(&self, pattern: &ByteTriplePattern<'_>, policy: &dyn GraphReadPolicy, after: Option<&[u8]>, limit: usize) -> Result<PatternScanPage, CoreQueryError> {
        if limit == 0 { return Err(CoreQueryError::InvalidPattern("limit must be at least 1")); }
        let graphs = session_scoped_graphs(self, pattern.graph, policy)?;
        let seek = after.map(decode_source_seek).transpose()?;
        let start_idx = seek.map_or(0, |(_, bg, _)| graphs.binary_search(&bg).unwrap_or_else(|i| i));
        let (mut rows, mut scanned_steps, mut last_pos, mut has_more) = (Vec::new(), 0_u64, None, false);
        for (offset, &graph) in graphs[start_idx..].iter().enumerate() {
            let (order, prefix) = plan(&Pattern { graph, subject: pattern.subject.map(<[u8]>::to_vec), predicate: pattern.predicate.map(<[u8]>::to_vec), object: pattern.object.map(<[u8]>::to_vec) });
            let lower = if offset == 0 && let Some((inc, bg, bk)) = seek && bg == graph {
                if inc { Bound::Included(bk) } else { Bound::Excluded(bk) }
            } else { Bound::Included(prefix.as_slice()) };
            let need = limit.saturating_sub(rows.len());
            if need == 0 {
                let (exists, cost) = self.prefix_exists(order, &prefix).map_err(|_| CoreQueryError::InvalidPattern("scan failed"))?;
                scanned_steps = scanned_steps.saturating_add(cost.scanned_rows);
                if exists { has_more = true; break; }
                continue;
            }
            let (pairs, graph_more, cost) = self.seek_after(order, &prefix, lower, need).map_err(|_| CoreQueryError::InvalidPattern("scan failed"))?;
            scanned_steps = scanned_steps.saturating_add(cost.scanned_rows);
            for (raw_key, triple) in pairs { rows.push(indexed_to_stored(&triple)?); last_pos = Some((graph, raw_key)); }
            if graph_more { has_more = true; break; }
        }
        Ok(PatternScanPage {
            rows,
            next_after: if has_more { last_pos.map(|(g, k)| encode_source_seek(SOURCE_SEEK_EXCLUDED, g, &k)) } else { None },
            scanned_steps,
        })
    }
    fn contains_pattern(&self, pattern: &ByteTriplePattern<'_>, policy: &dyn GraphReadPolicy) -> Result<(bool, u64), CoreQueryError> {
        let graphs = session_scoped_graphs(self, pattern.graph, policy)?;
        let mut scanned_steps = 0_u64;
        for graph in graphs {
            let (order, prefix) = plan(&Pattern { graph, subject: pattern.subject.map(<[u8]>::to_vec), predicate: pattern.predicate.map(<[u8]>::to_vec), object: pattern.object.map(<[u8]>::to_vec) });
            let (exists, cost) = self.prefix_exists(order, &prefix).map_err(|_| CoreQueryError::InvalidPattern("probe failed"))?;
            scanned_steps = scanned_steps.saturating_add(cost.scanned_rows);
            if exists { return Ok((true, scanned_steps)); }
        }
        Ok((false, scanned_steps))
    }
    fn lookup_assertion(&self, id: &AssertionRef, policy: &dyn GraphReadPolicy) -> Result<Option<StoredAssertion>, CoreQueryError> {
        if id.tag != HashProfile::RawBlake3_256.tag() || !policy.may_read(&LogicalGraphId::new(id.graph)) { return Ok(None); }
        self.lookup_assertion(&id.graph, AssertionKey { record: id.digest, index: id.index })
            .map_err(|_| CoreQueryError::InvalidPattern("lookup failed"))?
            .as_ref().map(indexed_to_stored).transpose()
    }
    fn resume_token(&self, a: &StoredAssertion, pat: &ByteTriplePattern<'_>, inc: bool) -> Result<Option<Vec<u8>>, CoreQueryError> {
        let t = IndexedTriple {
            key: AssertionKey { record: *a.record.content_id().digest(), index: a.index },
            graph: *a.graph.as_bytes(),
            subject: canonical_term_bytes(&a.triple.subject)?,
            predicate: canonical_term_bytes(&a.triple.predicate)?,
            object: canonical_term_bytes(&a.triple.object)?,
        };
        let (order, _) = plan(&Pattern { graph: t.graph, subject: pat.subject.map(<[u8]>::to_vec), predicate: pat.predicate.map(<[u8]>::to_vec), object: pat.object.map(<[u8]>::to_vec) });
        Ok(Some(encode_source_seek(if inc { SOURCE_SEEK_INCLUDED } else { SOURCE_SEEK_EXCLUDED }, t.graph, &row_key(&t, order))))
    }
}

impl TriplePatternSource for GraphIndex {
    fn readable_graphs(&self, p: &dyn GraphReadPolicy) -> Result<Vec<[u8; 32]>, CoreQueryError> { self.open_read_session().map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?.readable_graphs(p) }
    fn visible_frontier(&self, p: &dyn GraphReadPolicy) -> Result<Frontier, CoreQueryError> { self.open_read_session().map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?.visible_frontier(p) }
    fn scan_pattern(&self, pat: &ByteTriplePattern<'_>, p: &dyn GraphReadPolicy, a: Option<&[u8]>, l: usize) -> Result<PatternScanPage, CoreQueryError> { self.open_read_session().map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?.scan_pattern(pat, p, a, l) }
    fn contains_pattern(&self, pat: &ByteTriplePattern<'_>, p: &dyn GraphReadPolicy) -> Result<(bool, u64), CoreQueryError> { self.open_read_session().map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?.contains_pattern(pat, p) }
    fn lookup_assertion(&self, id: &AssertionRef, p: &dyn GraphReadPolicy) -> Result<Option<StoredAssertion>, CoreQueryError> { self.open_read_session().map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?.lookup_assertion(id, p) }
    fn resume_token(&self, a: &StoredAssertion, pat: &ByteTriplePattern<'_>, inc: bool) -> Result<Option<Vec<u8>>, CoreQueryError> { self.open_read_session().map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?.resume_token(a, pat, inc) }
}

/// Evaluates a stratified Datalog [`Program`] directly against [`GraphIndex`] inside one [`GraphReadSession`].
///
/// # Errors
///
/// [`DatalogError`] on invalid/unstratified programs, blown limits, or unavailable index.
pub fn evaluate_datalog(program: &Program, index: &GraphIndex, policy: &dyn GraphReadPolicy, limits: &DatalogLimits) -> Result<Evaluation, DatalogError> {
    let compiled = compile(program)?;
    let session = index.open_read_session().map_err(|_| DatalogError::InvalidProgram("graph index unavailable"))?;
    evaluate_with_source(&compiled, &session, policy, limits)
}

// ---------------------------------------------------------------------------
// Secondary covering index query evaluators (#21519)
// ---------------------------------------------------------------------------

/// Generic secondary covering-index page response.
fn execute_secondary_query<R>(
    index: &GraphIndex,
    policy: &dyn GraphReadPolicy,
    target_graph: [u8; 32],
    digest: [u8; 32],
    after: Option<&[u8]>,
    limit: usize,
    scan: impl FnOnce(&GraphReadSession<'_>, Option<&[u8]>) -> Result<(Vec<(Vec<u8>, R)>, bool, ScanCost), IndexError>,
) -> Result<(Vec<R>, Option<Vec<u8>>, ScanCost), QueryError> {
    if limit == 0 || limit > ROW_CEILING {
        return Err(IndexError::LimitOutOfRange(limit).into());
    }
    let readable_target = policy.may_read(&LogicalGraphId::new(target_graph));
    if !readable_target && policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
        return Err(QueryError::UnauthorizedGraph);
    }
    let session = index.open_read_session()?;
    let readable = session.readable_graphs(policy)?;
    let anchor = readable_snapshot_anchor(&session, &readable)?;
    let scope = single_scope_hash(&readable);
    let policy_epoch = policy.authority_generation();
    let after_key = match after {
        Some(bytes) => {
            let c = check_keyset_v2_cursor(bytes, &digest, &anchor, policy_epoch, &scope)?;
            if c.last_key.is_empty() {
                return Err(QueryError::CursorMismatch);
            }
            Some(c.last_key)
        }
        None => None,
    };
    if !readable_target {
        return Ok((Vec::new(), None, ScanCost::default()));
    }
    let (pairs, more, cost) = scan(&session, after_key.as_deref())?;
    let last_key = pairs.last().map(|(k, _)| k.clone());
    let rows = pairs.into_iter().map(|(_, e)| e).collect();
    let next_cursor = match (more, last_key) {
        (true, Some(lk)) => Some(
            KeysetCursorV2 {
                query_digest: digest,
                snapshot_anchor: anchor,
                policy_epoch,
                cap_scope_hash: scope,
                last_key: lk,
            }
            .encode(),
        ),
        _ => None,
    };
    Ok((rows, next_cursor, cost))
}

/// Bounded time-ordered feed query over `GRAPH_TYPE_TIME`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeTimeQuery {
    /// Logical graph.
    pub graph: [u8; 32],
    /// Type tag filter.
    pub type_tag: u64,
    /// Inclusive lower bound (`ts_or_seq`).
    pub from_ts: u64,
    /// Inclusive upper bound (`ts_or_seq`).
    pub to_ts: u64,
}

/// One page returned by [`TypeTimeQuery::execute`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeTimePage {
    /// Matching covering rows in `(ts_or_seq, subject, record, index)` order.
    pub rows: Vec<TypeTimeEntry>,
    /// Authority-bound cursor when more rows follow.
    pub next_cursor: Option<Vec<u8>>,
    /// Scan work.
    pub cost: ScanCost,
}

impl TypeTimeQuery {
    /// Executes one bounded page under `policy`.
    ///
    /// # Errors
    ///
    /// [`QueryError`] on invalid limit, unauthorized graph, bad cursor, or index error.
    pub fn execute(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<TypeTimePage, QueryError> {
        let mut h = blake3::Hasher::new_derive_key(TYPE_TIME_DOMAIN);
        h.update(&self.graph);
        h.update(&self.type_tag.to_be_bytes());
        h.update(&self.from_ts.to_be_bytes());
        h.update(&self.to_ts.to_be_bytes());
        let (rows, next_cursor, cost) = execute_secondary_query(
            index,
            policy,
            self.graph,
            *h.finalize().as_bytes(),
            after,
            limit,
            |s, a| s.scan_type_time(self.graph, self.type_tag, self.from_ts, self.to_ts, a, limit),
        )?;
        Ok(TypeTimePage { rows, next_cursor, cost })
    }
}

/// Bounded author-sequence query over `GRAPH_AUTHOR_SEQ`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthorSeqQuery {
    /// Logical graph.
    pub graph: [u8; 32],
    /// Author Ed25519 verifying key bytes.
    pub author_pk: [u8; 32],
    /// Inclusive lower sequence bound.
    pub from_seq: u64,
    /// Inclusive upper sequence bound.
    pub to_seq: u64,
}

/// One page returned by [`AuthorSeqQuery::execute`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorSeqPage {
    /// Matching covering rows in `(seq, record, index)` order.
    pub rows: Vec<AuthorSeqEntry>,
    /// Authority-bound cursor when more rows follow.
    pub next_cursor: Option<Vec<u8>>,
    /// Scan work.
    pub cost: ScanCost,
}

impl AuthorSeqQuery {
    /// Executes one bounded page under `policy`.
    ///
    /// # Errors
    ///
    /// [`QueryError`] on invalid limit, unauthorized graph, bad cursor, or index error.
    pub fn execute(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<AuthorSeqPage, QueryError> {
        let mut h = blake3::Hasher::new_derive_key(AUTHOR_SEQ_DOMAIN);
        h.update(&self.graph);
        h.update(&self.author_pk);
        h.update(&self.from_seq.to_be_bytes());
        h.update(&self.to_seq.to_be_bytes());
        let (rows, next_cursor, cost) = execute_secondary_query(
            index,
            policy,
            self.graph,
            *h.finalize().as_bytes(),
            after,
            limit,
            |s, a| s.scan_author_seq(self.graph, self.author_pk, self.from_seq, self.to_seq, a, limit),
        )?;
        Ok(AuthorSeqPage { rows, next_cursor, cost })
    }
}

/// Bounded Meadowcap/Willow 3D area query over `GRAPH_WILLOW_3D`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Willow3dQuery {
    /// Namespace ID (checked against `GraphReadPolicy`).
    pub namespace_id: [u8; 32],
    /// Optional subspace filter.
    pub subspace_id: Option<[u8; 32]>,
    /// Optional path prefix filter.
    pub path_prefix: Option<Vec<u8>>,
}

/// One page returned by [`Willow3dQuery::execute`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Willow3dPage {
    /// Matching covering rows in `(subspace_id, path, timestamp, record, index)` order.
    pub rows: Vec<Willow3dEntry>,
    /// Authority-bound cursor when more rows follow.
    pub next_cursor: Option<Vec<u8>>,
    /// Scan work.
    pub cost: ScanCost,
}

impl Willow3dQuery {
    /// Executes one bounded page under `policy`.
    ///
    /// # Errors
    ///
    /// [`QueryError`] on invalid limit, unauthorized namespace, bad cursor, or index error.
    pub fn execute(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
