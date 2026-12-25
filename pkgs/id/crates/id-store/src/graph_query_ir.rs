//! Indexed graph query IR evaluated by [`GraphIndex`] and [`GraphReadSession`].
//!
//! Covers single-pattern scans ([`GraphQueryIR`]), multi-pattern conjunctive joins
//! ([`GraphJoinIR`] with `O(page)` tight-prefix DFS and [`KeysetCursorV2`] / [`Cursor`]
//! keyset seeking), legacy [`JoinQuery`] compatibility, [`TriplePatternSource`] adapters,
//! Datalog evaluation ([`evaluate_datalog`]), and secondary covering index queries
//! ([`TypeTimeQuery`], [`AuthorSeqQuery`], [`Willow3dQuery`]).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::graph::cursor::{AssertionRef, Cursor, CursorError, Frontier, KeysetCursorV2};
use id_core::graph::datalog::{
    DatalogError, DatalogLimits, Evaluation, Program, compile, evaluate_with_source,
};
use id_core::graph::query::{
    ByteTriplePattern, DisclosureProfile, GraphReadPolicy, MAX_PATTERNS, Matched, PatternScanPage,
    Profile, Query as CoreQuery, QueryError as CoreQueryError, QueryPage as CoreQueryPage,
    Row as CoreRow, StoredAssertion, TermPattern as CoreTermPattern,
    TriplePattern as CoreTriplePattern, TriplePatternSource, canonical_term_bytes,
    encode_keyset_disambig_cursor, fold_frontiers, raw_triple_digest, resume_keyset_maybe_disambig,
    scope_hash as core_scope_hash,
};
use id_core::graph::term::{Term as CoreTerm, Triple as CoreTriple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

use crate::graph_index::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, Continuation, GraphIndex, GraphReadSession,
    IndexError, IndexedTriple, Pattern, ROW_CEILING, ScanCost, ScanOptions, SecondaryScanPage,
    TypeTimeEntry, TypeTimeQuery, Willow3dQuery, WillowEntry, plan, row_key,
};

const QUERY_DOMAIN: &str = "id graph query ir v1";
const SNAPSHOT_DOMAIN: &str = "id graph index snapshot v1";
const SECONDARY_SNAPSHOT_DOMAIN: &str = "id graph index secondary snapshot v1";
const GRAPH_FRONTIER_DOMAIN: &str = "id graph index graph frontier v1";
const SCOPE_DOMAIN: &str = "id graph query scope v1";
const SECONDARY_SCOPE_DOMAIN: &str = "id graph secondary query scope v1";
const JOIN_QUERY_DOMAIN: &str = "id graph join query ir v1";
const JOIN_SCOPE_DOMAIN: &str = "id graph join scope v1";
const SORT_QUERY_DOMAIN: &str = "id graph join sort query ir v1";
const TYPE_TIME_DOMAIN: &str = "id graph type time ir v1";
const AUTHOR_SEQ_DOMAIN: &str = "id graph author seq ir v1";
const WILLOW_3D_DOMAIN: &str = "id graph willow 3d ir v1";

const SOURCE_SEEK_EXCLUDED: u8 = 0;
const SOURCE_SEEK_INCLUDED: u8 = 1;
const SORTED_CURSOR_VERSION: u64 = 5;

/// Default bounded cap on intermediate join rows (and sorted-mode buffer rows)
/// evaluated by [`GraphJoinIR::execute`].
pub const DEFAULT_MAX_INTERMEDIATE_ROWS: usize = 10_000;

/// Hard ceiling callers cannot exceed when configuring [`GraphJoinIR::with_max_intermediate_rows`].
pub const HARD_MAX_INTERMEDIATE_ROWS: usize = 100_000;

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
    /// Evaluation produced more intermediate join rows (or sorted buffer rows)
    /// than the configured bounded cap.
    IntermediateRowsExceeded {
        /// Intermediate or buffered rows observed before stopping.
        rows: u64,
        /// Configured cap that was exceeded.
        limit: u64,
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
            Self::IntermediateRowsExceeded { .. } => "intermediate_rows_exceeded",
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
            Self::IntermediateRowsExceeded { rows, limit } => {
                write!(
                    f,
                    "query stopped after {rows} intermediate rows, exceeding cap of {limit}"
                )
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
        if !readable_target
            && policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized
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
                let cursor = check_keyset_v2_cursor(bytes, &digest, &anchor, policy_epoch, &scope)?;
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

        let page = session.scan_with_options(
            &self.pattern,
            continuation.as_ref(),
            limit,
            ScanOptions::default(),
        )?;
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
                let cursor = check_keyset_v2_cursor(bytes, &digest, &anchor, policy_epoch, &scope)?;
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
                    let encoded =
                        postcard::to_allocvec(last_row).map_err(|_| QueryError::CursorMismatch)?;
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
        std::env::temp_dir().join(format!("id-graph-join-ir-{}-{id}.redb", std::process::id()))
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

/// Sort direction for explicit ordering on [`GraphJoinIR`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDirection {
    /// Ascending order over canonical CBOR term bytes.
    Asc,
    /// Descending order over canonical CBOR term bytes.
    Desc,
}

impl SortDirection {
    const fn tag(self) -> u8 {
        match self {
            Self::Asc => 0,
            Self::Desc => 1,
        }
    }
}

/// Optional deterministic sort specification for [`GraphJoinIR`].
///
/// Primary ordering compares the canonical CBOR bytes of `variable` in
/// `direction`. Ties are broken deterministically in ascending order across
/// all bound variables (`(variable_name, canonical_bytes)`) and finally across
/// matched assertion identities `(graph, record, index, triple_digest)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JoinSortSpec {
    /// Bound variable name to sort by (primary sort key).
    pub variable: String,
    /// Sort direction for `variable`.
    pub direction: SortDirection,
}

impl JoinSortSpec {
    /// Constructs a new sort specification for `variable`.
    #[must_use]
    pub fn new(variable: impl Into<String>, direction: SortDirection) -> Self {
        Self {
            variable: variable.into(),
            direction,
        }
    }
}

/// Multi-pattern conjunctive query lowered onto `GraphIndex` `SPO`/`POS`/`OSP` scans
/// with `O(page)` tight-prefix DFS and `id-core` keyset [`Cursor`] seeking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphJoinIR {
    query: CoreQuery,
    max_intermediate_rows: usize,
    sort: Option<JoinSortSpec>,
}

impl GraphJoinIR {
    /// Validates and wraps a conjunctive [`id_core::graph::query::Query`].
    ///
    /// # Errors
    ///
    /// [`QueryError::InvalidPattern`] on empty/oversized patterns or unbound projections.
    pub fn new(query: CoreQuery) -> Result<Self, QueryError> {
        if query.patterns.is_empty() {
            return Err(QueryError::InvalidPattern("a query needs a pattern"));
        }
        if query.patterns.len() > MAX_PATTERNS {
            return Err(QueryError::InvalidPattern("too many patterns"));
        }
        if !query
            .projection
            .iter()
            .all(|v| pattern_binds_var(&query.patterns, v.name()))
        {
            return Err(QueryError::InvalidPattern(
                "projected variable is not in any pattern",
            ));
        }
        Ok(Self {
            query,
            max_intermediate_rows: DEFAULT_MAX_INTERMEDIATE_ROWS,
            sort: None,
        })
    }

    /// Sets the bounded cap on intermediate join rows (and sorted-mode buffer rows).
    ///
    /// # Errors
    ///
    /// [`QueryError::InvalidPattern`] when `max_rows` is zero or exceeds
    /// [`HARD_MAX_INTERMEDIATE_ROWS`].
    pub fn with_max_intermediate_rows(mut self, max_rows: usize) -> Result<Self, QueryError> {
        if max_rows == 0 {
            return Err(QueryError::InvalidPattern(
                "max_intermediate_rows must be at least 1",
            ));
        }
        if max_rows > HARD_MAX_INTERMEDIATE_ROWS {
            return Err(QueryError::InvalidPattern(
                "max_intermediate_rows exceeds hard cap",
            ));
        }
        self.max_intermediate_rows = max_rows;
        Ok(self)
    }

    /// Configures an explicit deterministic sort over a bound variable.
    ///
    /// Sorted execution materializes matches in a bounded buffer capped at
    /// [`Self::max_intermediate_rows`], sorts with deterministic tie-breaking
    /// across all bound variables and assertion identities, and paginates with
    /// a snapshot- and sort-bound cursor.
    ///
    /// # Errors
    ///
    /// [`QueryError::InvalidPattern`] when `sort.variable` is not bound in any pattern.
    pub fn with_sort(mut self, sort: JoinSortSpec) -> Result<Self, QueryError> {
        if !pattern_binds_var(&self.query.patterns, &sort.variable) {
            return Err(QueryError::InvalidPattern(
                "sort variable is not in any pattern",
            ));
        }
        self.sort = Some(sort);
        Ok(self)
    }

    /// Underlying [`id_core::graph::query::Query`].
    #[must_use]
    pub const fn query(&self) -> &CoreQuery {
        &self.query
    }

    /// Configured bounded cap on intermediate join rows (and sorted-mode buffer rows).
    #[must_use]
    pub const fn max_intermediate_rows(&self) -> usize {
        self.max_intermediate_rows
    }

    /// Configured optional deterministic sort specification.
    #[must_use]
    pub const fn sort(&self) -> Option<&JoinSortSpec> {
        self.sort.as_ref()
    }

    /// Executes one bounded page against `index` under `policy` and `profile`.
    ///
    /// # Errors
    ///
    /// [`QueryError`] on invalid limits, unauthorized graphs, expired/mismatched cursors,
    /// step-budget or intermediate-row exceedance, or term/index failure.
    pub fn execute(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        profile: &Profile,
    ) -> Result<CoreQueryPage, QueryError> {
        let limit_u32 = self.query.limit.unwrap_or(profile.page_default);
        if limit_u32 == 0 || limit_u32 > profile.row_ceiling {
            return Err(QueryError::InvalidPattern(
                "limit must be 1 to the profile's row ceiling",
            ));
        }
        let limit = usize::try_from(limit_u32).unwrap_or(ROW_CEILING);
        if limit > ROW_CEILING {
            return Err(IndexError::LimitOutOfRange(limit).into());
        }
        if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized
            && self
                .query
                .patterns
                .iter()
                .filter_map(|p| p.graph)
                .any(|g| !policy.may_read(&g))
        {
            return Err(QueryError::UnauthorizedGraph);
        }

        let compiled = self
            .query
            .patterns
            .iter()
            .map(compile_join_pattern)
            .collect::<Result<Vec<_>, _>>()?;
        let proj: Vec<String> = self
            .query
            .projection
            .iter()
            .map(|v| v.name().to_owned())
            .collect();
        let session = index.open_read_session()?;
        let readable = session.readable_graphs(policy)?;
        let frontier = readable_core_frontier(&session, &readable)?;
        let scope = core_scope_hash(&readable);
        let digest = self.query.digest();
        let policy_epoch = policy.authority_generation();
        let max_intermediate = u64::try_from(self.max_intermediate_rows).unwrap_or(u64::MAX);

        if let Some(sort) = &self.sort {
            return self.execute_sorted(
                &session,
                &compiled,
                &proj,
                &readable,
                policy,
                frontier,
                scope,
                digest,
                policy_epoch,
                limit,
                profile.max_steps,
                max_intermediate,
                sort,
            );
        }

        let resume_bounds: Option<Vec<([u8; 32], Vec<u8>)>> = match &self.query.cursor {
            Some(cursor) => {
                let (refs, disambig) =
                    resume_keyset_maybe_disambig(cursor, frontier, digest, policy_epoch, scope)?;
                if refs.len() != compiled.len() {
                    return Err(QueryError::CursorMismatch);
                }
                let (mut bounds, mut check_b) = (Vec::with_capacity(refs.len()), BTreeMap::new());
                for (idx, aref) in refs.iter().enumerate() {
                    if aref.tag != HashProfile::RawBlake3_256.tag()
                        || readable.binary_search(&aref.graph).is_err()
                    {
                        return Err(QueryError::CursorMismatch);
                    }
                    let cands = session.lookup_assertions(
                        &aref.graph,
                        AssertionKey {
                            record: aref.digest,
                            index: aref.index,
                        },
                    )?;
                    let triple = match disambig.as_ref().map(|d| d[idx]) {
                        Some(expected) => cands
                            .into_iter()
                            .find(|t| {
                                raw_triple_digest(&t.subject, &t.predicate, &t.object) == expected
                            })
                            .ok_or(QueryError::CursorMismatch)?,
                        None if cands.len() == 1 => {
                            cands.into_iter().next().ok_or(QueryError::CursorMismatch)?
                        }
                        None => return Err(QueryError::CursorMismatch),
                    };
                    let (order, _) = plan(&pattern_for(&compiled[idx], triple.graph, &check_b));
                    if !bind_join_pattern(&compiled[idx], &triple, &mut check_b) {
                        return Err(QueryError::CursorMismatch);
                    }
                    bounds.push((triple.graph, row_key(&triple, order)));
                }
                Some(bounds)
            }
            None => None,
        };

        let (mut rows, mut chosen, mut cost) = (
            Vec::with_capacity((limit + 1).min(128)),
            Vec::with_capacity(compiled.len()),
            ScanCost::default(),
        );
        let mut last_refs: Vec<Vec<(AssertionRef, [u8; 32])>> =
            Vec::with_capacity((limit + 1).min(128));
        let mut bindings = BTreeMap::new();
        let mut intermediate_rows = 0_u64;
        let _ = dfs_join(
            &session,
            &compiled,
            &proj,
            &readable,
            policy,
            resume_bounds.as_deref(),
            0,
            resume_bounds.is_some(),
            &mut bindings,
            &mut chosen,
            &mut rows,
            &mut last_refs,
            limit,
            profile.max_steps,
            max_intermediate,
            &mut intermediate_rows,
            &mut cost,
        )?;
        let more = rows.len() > limit;
        if more {
            rows.truncate(limit);
            last_refs.truncate(limit);
        }
        let next_cursor = if more {
            match last_refs.last() {
                Some(entries) => {
                    let refs: Vec<AssertionRef> = entries.iter().map(|(r, _)| *r).collect();
                    let mut has_collision = false;
                    for aref in &refs {
                        if session
                            .lookup_assertions(
                                &aref.graph,
                                AssertionKey {
                                    record: aref.digest,
                                    index: aref.index,
                                },
                            )?
                            .len()
                            > 1
                        {
                            has_collision = true;
                            break;
                        }
                    }
                    if has_collision {
                        let digests: Vec<[u8; 32]> = entries.iter().map(|(_, d)| *d).collect();
                        Some(encode_keyset_disambig_cursor(
                            frontier,
                            digest,
                            policy_epoch,
                            scope,
                            &refs,
                            &digests,
                        ))
                    } else {
                        Some(Cursor::keyset(frontier, digest, policy_epoch, scope, &refs))
                    }
                }
                None => None,
            }
        } else {
            None
        };
        Ok(CoreQueryPage {
            complete: !more,
            cost: id_core::graph::query::Cost {
                scanned: cost.scanned_rows,
                returned: u32::try_from(rows.len()).unwrap_or(u32::MAX),
            },
            rows,
            next_cursor,
            snapshot: frontier,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_sorted(
        &self,
        session: &GraphReadSession<'_>,
        compiled: &[CompiledJoinPattern],
        proj: &[String],
        readable: &[[u8; 32]],
        policy: &dyn GraphReadPolicy,
        frontier: Frontier,
        scope: [u8; 32],
        base_digest: [u8; 32],
        policy_epoch: u64,
        limit: usize,
        max_steps: u64,
        max_intermediate: u64,
        sort: &JoinSortSpec,
    ) -> Result<CoreQueryPage, QueryError> {
        let sort_digest = sorted_query_digest(base_digest, sort);
        let after_count = match &self.query.cursor {
            Some(cursor) => decode_sorted_cursor(
                cursor.as_bytes(),
                sort_digest,
                frontier,
                policy_epoch,
                scope,
            )?,
            None => 0,
        };

        let mut candidates = Vec::new();
        let mut chosen = Vec::with_capacity(compiled.len());
        let mut bindings = BTreeMap::new();
        let mut cost = ScanCost::default();
        let mut intermediate_rows = 0_u64;
        dfs_join_collect(
            session,
            compiled,
            proj,
            readable,
            policy,
            0,
            &mut bindings,
            &mut chosen,
            &mut candidates,
            self.max_intermediate_rows,
            max_steps,
            max_intermediate,
            &mut intermediate_rows,
            &mut cost,
            &sort.variable,
        )?;

        candidates.sort_by(|a, b| {
            let primary = match sort.direction {
                SortDirection::Asc => a.sort_key.cmp(&b.sort_key),
                SortDirection::Desc => b.sort_key.cmp(&a.sort_key),
            };
            primary
                .then_with(|| a.all_bindings.cmp(&b.all_bindings))
                .then_with(|| a.matched_key.cmp(&b.matched_key))
        });

        let start = usize::try_from(after_count).map_err(|_| QueryError::CursorMismatch)?;
        if self.query.cursor.is_some() && start >= candidates.len() {
            return Err(QueryError::CursorMismatch);
        }
        let end = start.saturating_add(limit).min(candidates.len());
        let more = end < candidates.len();
        let rows: Vec<CoreRow> = candidates
            .into_iter()
            .skip(start)
            .take(end.saturating_sub(start))
            .map(|c| c.row)
            .collect();
        let next_cursor = if more {
            let next_after = u64::try_from(end).map_err(|_| QueryError::CursorMismatch)?;
            Some(encode_sorted_cursor(
                frontier,
                sort_digest,
                policy_epoch,
                scope,
                next_after,
            )?)
        } else {
            None
        };
        Ok(CoreQueryPage {
            complete: !more,
            cost: id_core::graph::query::Cost {
                scanned: cost.scanned_rows,
                returned: u32::try_from(rows.len()).unwrap_or(u32::MAX),
            },
            rows,
            next_cursor,
            snapshot: frontier,
        })
    }
}

fn pattern_binds_var(patterns: &[CoreTriplePattern], name: &str) -> bool {
    patterns.iter().any(|p| {
        [&p.subject, &p.predicate, &p.object]
            .into_iter()
            .any(|pos| matches!(pos, Some(CoreTermPattern::Var(pv)) if pv.name() == name))
    })
}

fn sorted_query_digest(base_digest: [u8; 32], sort: &JoinSortSpec) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(SORT_QUERY_DOMAIN);
    hasher.update(&base_digest);
    let var_bytes = sort.variable.as_bytes();
    hasher.update(&(var_bytes.len() as u64).to_be_bytes());
    hasher.update(var_bytes);
    hasher.update(&[sort.direction.tag()]);
    *hasher.finalize().as_bytes()
}

fn encode_sorted_cursor(
    frontier: Frontier,
    sort_digest: [u8; 32],
    policy_epoch: u64,
    scope: [u8; 32],
    after_count: u64,
) -> Result<Cursor, QueryError> {
    let bytes = encode_canonical(&Value::Array(vec![
        Value::UInt(SORTED_CURSOR_VERSION),
        Value::Bytes(frontier.0.to_vec()),
        Value::Bytes(sort_digest.to_vec()),
        Value::UInt(policy_epoch),
        Value::Bytes(scope.to_vec()),
        Value::UInt(after_count),
    ]))
    .map_err(|_| QueryError::InvalidTermEncoding)?;
    Ok(Cursor::from_bytes(bytes))
}

fn decode_bytes32(value: &Value) -> Result<[u8; 32], QueryError> {
    let Value::Bytes(bytes) = value else {
        return Err(QueryError::CursorMismatch);
    };
    bytes
        .as_slice()
        .try_into()
        .map_err(|_| QueryError::CursorMismatch)
}

fn decode_sorted_cursor(
    bytes: &[u8],
    expected_sort_digest: [u8; 32],
    expected_frontier: Frontier,
    expected_policy_epoch: u64,
    expected_scope: [u8; 32],
) -> Result<u64, QueryError> {
    let Value::Array(items) = decode_canonical(bytes).map_err(|_| QueryError::CursorMismatch)?
    else {
        return Err(QueryError::CursorMismatch);
    };
    if items.len() != 6 || items[0] != Value::UInt(SORTED_CURSOR_VERSION) {
        return Err(QueryError::CursorMismatch);
    }
    let frontier = decode_bytes32(&items[1])?;
    let sort_digest = decode_bytes32(&items[2])?;
    let Value::UInt(policy_epoch) = items[3] else {
        return Err(QueryError::CursorMismatch);
    };
    let scope = decode_bytes32(&items[4])?;
    let Value::UInt(after_count) = items[5] else {
        return Err(QueryError::CursorMismatch);
    };
    if after_count == 0 || sort_digest != expected_sort_digest {
        return Err(QueryError::CursorMismatch);
    }
    if frontier != expected_frontier.0
        || policy_epoch != expected_policy_epoch
        || scope != expected_scope
    {
        return Err(QueryError::CursorExpired);
    }
    Ok(after_count)
}

struct SortedCandidate {
    sort_key: Vec<u8>,
    all_bindings: BTreeMap<String, Vec<u8>>,
    matched_key: Vec<([u8; 32], [u8; 32], u32, [u8; 32])>,
    row: CoreRow,
}

fn compile_join_pattern(p: &CoreTriplePattern) -> Result<CompiledJoinPattern, QueryError> {
    let conv =
        |pos: Option<&CoreTermPattern>| -> Result<Option<Result<Vec<u8>, String>>, QueryError> {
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

fn pattern_for(
    jp: &CompiledJoinPattern,
    graph: [u8; 32],
    b: &BTreeMap<String, Vec<u8>>,
) -> Pattern {
    let res = |pos: Option<&Result<Vec<u8>, String>>| -> Option<Vec<u8>> {
        match pos {
            None => None,
            Some(Ok(bytes)) => Some(bytes.clone()),
            Some(Err(name)) => b.get(name).cloned(),
        }
    };
    Pattern {
        graph,
        subject: res(jp.subject.as_ref()),
        predicate: res(jp.predicate.as_ref()),
        object: res(jp.object.as_ref()),
    }
}

fn bind_join_pos(
    pos: Option<&Result<Vec<u8>, String>>,
    val: &[u8],
    b: &mut BTreeMap<String, Vec<u8>>,
) -> bool {
    match pos {
        None => true,
        Some(Ok(e)) => e.as_slice() == val,
        Some(Err(n)) => match b.get(n) {
            Some(ex) => ex.as_slice() == val,
            None => {
                b.insert(n.clone(), val.to_vec());
                true
            }
        },
    }
}

fn bind_join_pattern(
    jp: &CompiledJoinPattern,
    t: &IndexedTriple,
    b: &mut BTreeMap<String, Vec<u8>>,
) -> bool {
    jp.graph.is_none_or(|g| g == t.graph)
        && bind_join_pos(jp.subject.as_ref(), &t.subject, b)
        && bind_join_pos(jp.predicate.as_ref(), &t.predicate, b)
        && bind_join_pos(jp.object.as_ref(), &t.object, b)
}

fn bind_join_pos_undo(
    pos: Option<&Result<Vec<u8>, String>>,
    val: &[u8],
    b: &mut BTreeMap<String, Vec<u8>>,
    inserted: &mut Vec<String>,
) -> bool {
    match pos {
        None => true,
        Some(Ok(e)) => e.as_slice() == val,
        Some(Err(n)) => match b.get(n) {
            Some(ex) => ex.as_slice() == val,
            None => {
                b.insert(n.clone(), val.to_vec());
                inserted.push(n.clone());
                true
            }
        },
    }
}

fn bind_join_pattern_undo(
    jp: &CompiledJoinPattern,
    t: &IndexedTriple,
    b: &mut BTreeMap<String, Vec<u8>>,
    inserted: &mut Vec<String>,
) -> bool {
    jp.graph.is_none_or(|g| g == t.graph)
        && bind_join_pos_undo(jp.subject.as_ref(), &t.subject, b, inserted)
        && bind_join_pos_undo(jp.predicate.as_ref(), &t.predicate, b, inserted)
        && bind_join_pos_undo(jp.object.as_ref(), &t.object, b, inserted)
}

#[allow(clippy::too_many_arguments)]
fn dfs_join(
    session: &GraphReadSession<'_>,
    patterns: &[CompiledJoinPattern],
    projection: &[String],
    readable: &[[u8; 32]],
    policy: &dyn GraphReadPolicy,
    resume_bounds: Option<&[([u8; 32], Vec<u8>)]>,
    depth: usize,
    tight: bool,
    bindings: &mut BTreeMap<String, Vec<u8>>,
    chosen: &mut Vec<IndexedTriple>,
    out: &mut Vec<CoreRow>,
    out_refs: &mut Vec<Vec<(AssertionRef, [u8; 32])>>,
    limit: usize,
    max_steps: u64,
    max_intermediate: u64,
    intermediate_rows: &mut u64,
    cost: &mut ScanCost,
) -> Result<bool, QueryError> {
    if depth == patterns.len() {
        let values = projection
            .iter()
            .map(|n| {
                CoreTerm::from_bytes(&bindings[n]).map_err(|_| QueryError::InvalidTermEncoding)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let matched = chosen
            .iter()
            .map(|t| Matched {
                record: EnvelopeId::from_content_id(ContentId::new(
                    HashProfile::RawBlake3_256,
                    t.key.record,
                )),
                index: t.key.index,
                source_record: None,
            })
            .collect();
        let refs = chosen
            .iter()
            .map(|t| {
                (
                    AssertionRef {
                        graph: t.graph,
                        tag: HashProfile::RawBlake3_256.tag(),
                        digest: t.key.record,
                        index: t.key.index,
                    },
                    raw_triple_digest(&t.subject, &t.predicate, &t.object),
                )
            })
            .collect();
        out.push(CoreRow { values, matched });
        out_refs.push(refs);
        return Ok(out.len() > limit);
    }
    let pattern = &patterns[depth];
    let single;
    let graphs: &[[u8; 32]] = match pattern.graph {
        Some(g) => {
            if !policy.may_read(&LogicalGraphId::new(g)) {
                return Ok(false);
            }
            single = [g];
            &single[..]
        }
        None => readable,
    };
    if graphs.is_empty() {
        return Ok(false);
    }
    let bound = if tight {
        resume_bounds.map(|b| &b[depth])
    } else {
        None
    };
    let start_idx = bound.map_or(0, |(bg, _)| graphs.binary_search(bg).unwrap_or_else(|i| i));
    let is_last = depth + 1 == patterns.len();

    for &graph in &graphs[start_idx..] {
        let (order, prefix) = plan(&pattern_for(pattern, graph, bindings));
        let bound_key = bound
            .filter(|(bg, _)| *bg == graph)
            .map(|(_, k)| k.as_slice());
        let (mut next_start, mut first_chunk) = (None::<Vec<u8>>, true);
        let mut inserted: Vec<String> = Vec::with_capacity(3);
        loop {
            let lower = if let Some(ref lk) = next_start {
                Bound::Excluded(lk.as_slice())
            } else if first_chunk && let Some(bk) = bound_key {
                if is_last {
                    Bound::Excluded(bk)
                } else {
                    Bound::Included(bk)
                }
            } else {
                Bound::Included(prefix.as_slice())
            };
            first_chunk = false;
            let rem = max_steps.saturating_sub(cost.scanned_rows);
            let chunk_limit = if is_last {
                (limit + 1)
                    .saturating_sub(out.len())
                    .min(usize::try_from(rem.saturating_add(1)).unwrap_or(256))
                    .clamp(1, 256)
            } else {
                usize::try_from(rem.saturating_add(1).clamp(1, 256)).unwrap_or(256)
            };
            let (pairs, more, seek_cost) =
                session.seek_after(order, &prefix, lower, chunk_limit)?;
            let retracted_rows = seek_cost
                .scanned_rows
                .saturating_sub(pairs.len() as u64 + u64::from(more));
            cost.scanned_rows = cost.scanned_rows.saturating_add(retracted_rows);
            cost.scanned_bytes = cost.scanned_bytes.saturating_add(seek_cost.scanned_bytes);
            if cost.scanned_rows > max_steps {
                return Err(QueryError::BudgetExceeded {
                    scanned: cost.scanned_rows,
                });
            }
            let last_key = pairs.last().map(|(k, _)| k.clone());
            for (raw_key, triple) in pairs {
                cost.scanned_rows = cost.scanned_rows.saturating_add(1);
                if cost.scanned_rows > max_steps {
                    return Err(QueryError::BudgetExceeded {
                        scanned: cost.scanned_rows,
                    });
                }
                inserted.clear();
                let matched = bind_join_pattern_undo(pattern, &triple, bindings, &mut inserted);
                if matched {
                    if !is_last {
                        *intermediate_rows = intermediate_rows.saturating_add(1);
                        if *intermediate_rows > max_intermediate {
                            return Err(QueryError::IntermediateRowsExceeded {
                                rows: *intermediate_rows,
                                limit: max_intermediate,
                            });
                        }
                    }
                    let child_tight = bound_key == Some(raw_key.as_slice());
                    chosen.push(triple);
                    let res = dfs_join(
                        session,
                        patterns,
                        projection,
                        readable,
                        policy,
                        resume_bounds,
                        depth + 1,
                        child_tight,
                        bindings,
                        chosen,
                        out,
                        out_refs,
                        limit,
                        max_steps,
                        max_intermediate,
                        intermediate_rows,
                        cost,
                    );
                    chosen.pop();
                    for key in inserted.drain(..) {
                        bindings.remove(&key);
                    }
                    if res? {
                        return Ok(true);
                    }
                } else {
                    for key in inserted.drain(..) {
                        bindings.remove(&key);
                    }
                }
            }
            if !more || last_key.is_none() {
                break;
            }
            next_start = last_key;
        }
    }
    Ok(false)
}

#[allow(clippy::too_many_arguments)]
fn dfs_join_collect(
    session: &GraphReadSession<'_>,
    patterns: &[CompiledJoinPattern],
    projection: &[String],
    readable: &[[u8; 32]],
    policy: &dyn GraphReadPolicy,
    depth: usize,
    bindings: &mut BTreeMap<String, Vec<u8>>,
    chosen: &mut Vec<IndexedTriple>,
    out: &mut Vec<SortedCandidate>,
    max_candidates: usize,
    max_steps: u64,
    max_intermediate: u64,
    intermediate_rows: &mut u64,
    cost: &mut ScanCost,
    sort_var: &str,
) -> Result<(), QueryError> {
    if depth == patterns.len() {
        if out.len() >= max_candidates {
            return Err(QueryError::IntermediateRowsExceeded {
                rows: u64::try_from(out.len())
                    .unwrap_or(u64::MAX)
                    .saturating_add(1),
                limit: max_intermediate,
            });
        }
        let sort_key = bindings
            .get(sort_var)
            .cloned()
            .ok_or(QueryError::InvalidPattern(
                "sort variable is not in any pattern",
            ))?;
        let values = projection
            .iter()
            .map(|n| {
                let bytes = bindings.get(n).ok_or(QueryError::InvalidPattern(
                    "projected variable is not in any pattern",
                ))?;
                CoreTerm::from_bytes(bytes).map_err(|_| QueryError::InvalidTermEncoding)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let matched = chosen
            .iter()
            .map(|t| Matched {
                record: EnvelopeId::from_content_id(ContentId::new(
                    HashProfile::RawBlake3_256,
                    t.key.record,
                )),
                index: t.key.index,
                source_record: None,
            })
            .collect();
        let matched_key = chosen
            .iter()
            .map(|t| {
                (
                    t.graph,
                    t.key.record,
                    t.key.index,
                    raw_triple_digest(&t.subject, &t.predicate, &t.object),
                )
            })
            .collect();
        out.push(SortedCandidate {
            sort_key,
            all_bindings: bindings.clone(),
            matched_key,
            row: CoreRow { values, matched },
        });
        return Ok(());
    }
    let pattern = &patterns[depth];
    let single;
    let graphs: &[[u8; 32]] = match pattern.graph {
        Some(g) => {
            if !policy.may_read(&LogicalGraphId::new(g)) {
                return Ok(());
            }
            single = [g];
            &single[..]
        }
        None => readable,
    };
    if graphs.is_empty() {
        return Ok(());
    }
    let is_last = depth + 1 == patterns.len();

    for &graph in graphs {
        let (order, prefix) = plan(&pattern_for(pattern, graph, bindings));
        let mut next_start: Option<Vec<u8>> = None;
        let mut inserted: Vec<String> = Vec::with_capacity(3);
        loop {
            let lower = match next_start.as_deref() {
                Some(lk) => Bound::Excluded(lk),
                None => Bound::Included(prefix.as_slice()),
            };
            let rem = max_steps.saturating_sub(cost.scanned_rows);
            let chunk_limit = usize::try_from(rem.saturating_add(1).clamp(1, 256)).unwrap_or(256);
            let (pairs, more, seek_cost) =
                session.seek_after(order, &prefix, lower, chunk_limit)?;
            let retracted_rows = seek_cost
                .scanned_rows
                .saturating_sub(pairs.len() as u64 + u64::from(more));
            cost.scanned_rows = cost.scanned_rows.saturating_add(retracted_rows);
            cost.scanned_bytes = cost.scanned_bytes.saturating_add(seek_cost.scanned_bytes);
            if cost.scanned_rows > max_steps {
                return Err(QueryError::BudgetExceeded {
                    scanned: cost.scanned_rows,
                });
            }
            let last_key = pairs.last().map(|(k, _)| k.clone());
            for (_, triple) in pairs {
                cost.scanned_rows = cost.scanned_rows.saturating_add(1);
                if cost.scanned_rows > max_steps {
                    return Err(QueryError::BudgetExceeded {
                        scanned: cost.scanned_rows,
                    });
                }
                inserted.clear();
                let matched = bind_join_pattern_undo(pattern, &triple, bindings, &mut inserted);
                if matched {
                    if !is_last {
                        *intermediate_rows = intermediate_rows.saturating_add(1);
                        if *intermediate_rows > max_intermediate {
                            return Err(QueryError::IntermediateRowsExceeded {
                                rows: *intermediate_rows,
                                limit: max_intermediate,
                            });
                        }
                    }
                    chosen.push(triple);
                    let res = dfs_join_collect(
                        session,
                        patterns,
                        projection,
                        readable,
                        policy,
                        depth + 1,
                        bindings,
                        chosen,
                        out,
                        max_candidates,
                        max_steps,
                        max_intermediate,
                        intermediate_rows,
                        cost,
                        sort_var,
                    );
                    chosen.pop();
                    for key in inserted.drain(..) {
                        bindings.remove(&key);
                    }
                    res?;
                } else {
                    for key in inserted.drain(..) {
                        bindings.remove(&key);
                    }
                }
            }
            if !more || last_key.is_none() {
                break;
            }
            next_start = last_key;
        }
    }
    Ok(())
}

/// Evaluates an [`id_core::graph::query::Query`] directly over [`GraphIndex`] using
/// `O(page)` tight-prefix DFS and `Cursor::keyset` (v3, with v4 disambiguation for
/// colliding `(graph, record, index)` boundaries).
///
/// # Errors
///
/// See [`GraphJoinIR::execute`].
pub fn run_core_query(
    query: &CoreQuery,
    index: &GraphIndex,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
) -> Result<CoreQueryPage, QueryError> {
    GraphJoinIR::new(query.clone())?.execute(index, policy, profile)
}

fn indexed_to_stored(t: &IndexedTriple) -> Result<StoredAssertion, CoreQueryError> {
    Ok(StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            t.key.record,
        )),
        index: t.key.index,
        graph: LogicalGraphId::new(t.graph),
        triple: CoreTriple::new(
            CoreTerm::from_bytes(&t.subject)
                .map_err(|_| CoreQueryError::InvalidPattern("bad subject CBOR"))?,
            CoreTerm::from_bytes(&t.predicate)
                .map_err(|_| CoreQueryError::InvalidPattern("bad predicate CBOR"))?,
            CoreTerm::from_bytes(&t.object)
                .map_err(|_| CoreQueryError::InvalidPattern("bad object CBOR"))?,
        ),
        source_record: None,
    })
}

fn encode_source_seek(mode: u8, graph: [u8; 32], key: &[u8]) -> Vec<u8> {
    [&[mode][..], &graph[..], key].concat()
}

fn decode_source_seek(bytes: &[u8]) -> Result<(bool, [u8; 32], &[u8]), CoreQueryError> {
    if bytes.len() < 33 || bytes[0] > 1 {
        return Err(CoreQueryError::CursorMismatch);
    }
    Ok((
        bytes[0] == SOURCE_SEEK_INCLUDED,
        bytes[1..33]
            .try_into()
            .map_err(|_| CoreQueryError::CursorMismatch)?,
        &bytes[33..],
    ))
}

fn session_scoped_graphs(
    session: &GraphReadSession<'_>,
    graph: Option<[u8; 32]>,
    policy: &dyn GraphReadPolicy,
) -> Result<Vec<[u8; 32]>, CoreQueryError> {
    match graph {
        Some(g) if !policy.may_read(&LogicalGraphId::new(g)) => {
            if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
                return Err(CoreQueryError::UnauthorizedGraph);
            }
            Ok(Vec::new())
        }
        Some(g) => Ok(vec![g]),
        None => TriplePatternSource::readable_graphs(session, policy),
    }
}

impl TriplePatternSource for GraphReadSession<'_> {
    fn readable_graphs(
        &self,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Vec<[u8; 32]>, CoreQueryError> {
        self.readable_graphs(policy)
            .map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))
    }
    fn visible_frontier(&self, policy: &dyn GraphReadPolicy) -> Result<Frontier, CoreQueryError> {
        let readable = self
            .readable_graphs(policy)
            .map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))?;
        readable_core_frontier(self, &readable)
            .map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))
    }
    fn scan_pattern(
        &self,
        pattern: &ByteTriplePattern<'_>,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<PatternScanPage, CoreQueryError> {
        if limit == 0 {
            return Err(CoreQueryError::InvalidPattern("limit must be at least 1"));
        }
        let graphs = session_scoped_graphs(self, pattern.graph, policy)?;
        let seek = after.map(decode_source_seek).transpose()?;
        let start_idx = seek.map_or(0, |(_, bg, _)| {
            graphs.binary_search(&bg).unwrap_or_else(|i| i)
        });
        let (mut rows, mut scanned_steps, mut last_pos, mut has_more) =
            (Vec::new(), 0_u64, None, false);
        'graphs: for (offset, &graph) in graphs[start_idx..].iter().enumerate() {
            let (order, prefix) = plan(&Pattern {
                graph,
                subject: pattern.subject.map(<[u8]>::to_vec),
                predicate: pattern.predicate.map(<[u8]>::to_vec),
                object: pattern.object.map(<[u8]>::to_vec),
            });
            let mut cur_lower_owned: Option<Vec<u8>> = None;
            let mut first_chunk = true;
            loop {
                let need = limit.saturating_sub(rows.len());
                if need == 0 {
                    let (exists, cost) = self
                        .prefix_exists(order, &prefix)
                        .map_err(|_| CoreQueryError::InvalidPattern("scan failed"))?;
                    scanned_steps = scanned_steps.saturating_add(cost.scanned_rows);
                    if exists {
                        has_more = true;
                        break 'graphs;
                    }
                    break;
                }
                let lower = if let Some(ref last) = cur_lower_owned {
                    Bound::Excluded(last.as_slice())
                } else if first_chunk
                    && offset == 0
                    && let Some((inc, bg, bk)) = seek
                    && bg == graph
                {
                    if inc {
                        Bound::Included(bk)
                    } else {
                        Bound::Excluded(bk)
                    }
                } else {
                    Bound::Included(prefix.as_slice())
                };
                first_chunk = false;
                let (pairs, graph_more, cost) = self
                    .seek_after(order, &prefix, lower, need.min(ROW_CEILING))
                    .map_err(|_| CoreQueryError::InvalidPattern("scan failed"))?;
                let continuing_same_graph = graph_more && rows.len() + pairs.len() < limit;
                scanned_steps = scanned_steps.saturating_add(
                    cost.scanned_rows
                        .saturating_sub(u64::from(continuing_same_graph)),
                );
                for (raw_key, triple) in pairs {
                    rows.push(indexed_to_stored(&triple)?);
                    last_pos = Some((graph, raw_key));
                }
                if !graph_more {
                    break;
                }
                if rows.len() >= limit {
                    has_more = true;
                    break 'graphs;
                }
                cur_lower_owned = last_pos.as_ref().map(|(_, k)| k.clone());
                if cur_lower_owned.is_none() {
                    break;
                }
            }
        }
        Ok(PatternScanPage {
            rows,
            next_after: if has_more {
                last_pos.map(|(g, k)| encode_source_seek(SOURCE_SEEK_EXCLUDED, g, &k))
            } else {
                None
            },
            scanned_steps,
        })
    }
    fn contains_pattern(
        &self,
        pattern: &ByteTriplePattern<'_>,
        policy: &dyn GraphReadPolicy,
    ) -> Result<(bool, u64), CoreQueryError> {
        let graphs = session_scoped_graphs(self, pattern.graph, policy)?;
        let mut scanned_steps = 0_u64;
        for graph in graphs {
            let (order, prefix) = plan(&Pattern {
                graph,
                subject: pattern.subject.map(<[u8]>::to_vec),
                predicate: pattern.predicate.map(<[u8]>::to_vec),
                object: pattern.object.map(<[u8]>::to_vec),
            });
            let (exists, cost) = self
                .prefix_exists(order, &prefix)
                .map_err(|_| CoreQueryError::InvalidPattern("probe failed"))?;
            scanned_steps = scanned_steps.saturating_add(cost.scanned_rows);
            if exists {
                return Ok((true, scanned_steps));
            }
        }
        Ok((false, scanned_steps))
    }
    fn lookup_assertion(
        &self,
        id: &AssertionRef,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Option<StoredAssertion>, CoreQueryError> {
        if id.tag != HashProfile::RawBlake3_256.tag()
            || !policy.may_read(&LogicalGraphId::new(id.graph))
        {
            return Ok(None);
        }
        self.lookup_assertion(
            &id.graph,
            AssertionKey {
                record: id.digest,
                index: id.index,
            },
        )
        .map_err(|_| CoreQueryError::InvalidPattern("lookup failed"))?
        .as_ref()
        .map(indexed_to_stored)
        .transpose()
    }
    fn lookup_assertions(
        &self,
        id: &AssertionRef,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Vec<StoredAssertion>, CoreQueryError> {
        if id.tag != HashProfile::RawBlake3_256.tag()
            || !policy.may_read(&LogicalGraphId::new(id.graph))
        {
            return Ok(Vec::new());
        }
        self.lookup_assertions(
            &id.graph,
            AssertionKey {
                record: id.digest,
                index: id.index,
            },
        )
        .map_err(|_| CoreQueryError::InvalidPattern("lookup failed"))?
        .iter()
        .map(indexed_to_stored)
        .collect()
    }
    fn resume_token(
        &self,
        a: &StoredAssertion,
        pat: &ByteTriplePattern<'_>,
        inc: bool,
    ) -> Result<Option<Vec<u8>>, CoreQueryError> {
        let t = IndexedTriple {
            key: AssertionKey {
                record: *a.record.content_id().digest(),
                index: a.index,
            },
            graph: *a.graph.as_bytes(),
            subject: canonical_term_bytes(&a.triple.subject)?,
            predicate: canonical_term_bytes(&a.triple.predicate)?,
            object: canonical_term_bytes(&a.triple.object)?,
        };
        let (order, _) = plan(&Pattern {
            graph: t.graph,
            subject: pat.subject.map(<[u8]>::to_vec),
            predicate: pat.predicate.map(<[u8]>::to_vec),
            object: pat.object.map(<[u8]>::to_vec),
        });
        Ok(Some(encode_source_seek(
            if inc {
                SOURCE_SEEK_INCLUDED
            } else {
                SOURCE_SEEK_EXCLUDED
            },
            t.graph,
            &row_key(&t, order),
        )))
    }
}

impl TriplePatternSource for GraphIndex {
    fn readable_graphs(&self, p: &dyn GraphReadPolicy) -> Result<Vec<[u8; 32]>, CoreQueryError> {
        let session = self
            .open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?;
        TriplePatternSource::readable_graphs(&session, p)
    }
    fn visible_frontier(&self, p: &dyn GraphReadPolicy) -> Result<Frontier, CoreQueryError> {
        self.open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?
            .visible_frontier(p)
    }
    fn scan_pattern(
        &self,
        pat: &ByteTriplePattern<'_>,
        p: &dyn GraphReadPolicy,
        a: Option<&[u8]>,
        l: usize,
    ) -> Result<PatternScanPage, CoreQueryError> {
        self.open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?
            .scan_pattern(pat, p, a, l)
    }
    fn contains_pattern(
        &self,
        pat: &ByteTriplePattern<'_>,
        p: &dyn GraphReadPolicy,
    ) -> Result<(bool, u64), CoreQueryError> {
        self.open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?
            .contains_pattern(pat, p)
    }
    fn lookup_assertion(
        &self,
        id: &AssertionRef,
        p: &dyn GraphReadPolicy,
    ) -> Result<Option<StoredAssertion>, CoreQueryError> {
        let session = self
            .open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?;
        TriplePatternSource::lookup_assertion(&session, id, p)
    }
    fn lookup_assertions(
        &self,
        id: &AssertionRef,
        p: &dyn GraphReadPolicy,
    ) -> Result<Vec<StoredAssertion>, CoreQueryError> {
        let session = self
            .open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?;
        TriplePatternSource::lookup_assertions(&session, id, p)
    }
    fn resume_token(
        &self,
        a: &StoredAssertion,
        pat: &ByteTriplePattern<'_>,
        inc: bool,
    ) -> Result<Option<Vec<u8>>, CoreQueryError> {
        self.open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("unavailable"))?
            .resume_token(a, pat, inc)
    }
}

/// Evaluates a stratified Datalog [`Program`] directly against [`GraphIndex`] inside one [`GraphReadSession`].
///
/// # Errors
///
/// [`DatalogError`] on invalid/unstratified programs, blown limits, or unavailable index.
pub fn evaluate_datalog(
    program: &Program,
    index: &GraphIndex,
    policy: &dyn GraphReadPolicy,
    limits: &DatalogLimits,
) -> Result<Evaluation, DatalogError> {
    let compiled = compile(program)?;
    let session = index
        .open_read_session()
        .map_err(|_| DatalogError::InvalidProgram("graph index unavailable"))?;
    evaluate_with_source(&compiled, &session, policy, limits)
}

// ---------------------------------------------------------------------------
// Policy-enforcing wrappers over graph_index secondary queries (#21519 / #27726)
// ---------------------------------------------------------------------------

/// Capability-scoped page wrapping `graph_index` secondary covering scans with
/// `GraphReadPolicy`, `LowDisclosure` zero reads, and authority-bound `KeysetCursorV2`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicySecondaryPage<T> {
    /// Matching covering rows.
    pub rows: Vec<T>,
    /// Authority-bound `KeysetCursorV2` when more rows follow.
    pub next_cursor: Option<Vec<u8>>,
    /// Index scan work.
    pub cost: ScanCost,
}

#[derive(Clone, Copy)]
enum SecondaryKind {
    TypeTime,
    AuthorSeq,
    Willow3d,
}

fn secondary_snapshot_anchor(
    session: &GraphReadSession<'_>,
    readable: &[[u8; 32]],
    kind: SecondaryKind,
) -> Result<[u8; 32], QueryError> {
    let primary = readable_snapshot_anchor(session, readable)?;
    let st = session.state();
    let (tag, sec) = match kind {
        SecondaryKind::TypeTime => (1u8, st.type_time),
        SecondaryKind::AuthorSeq => (2u8, st.author_seq),
        SecondaryKind::Willow3d => (3u8, st.willow_3d),
    };
    let mut h = blake3::Hasher::new_derive_key(SECONDARY_SNAPSHOT_DOMAIN);
    h.update(&primary);
    h.update(&[tag]);
    h.update(&sec.count.to_be_bytes());
    h.update(&sec.digest);
    h.update(&st.retractions.count.to_be_bytes());
    h.update(&st.retractions.digest);
    h.update(&session.epoch().to_be_bytes());
    Ok(*h.finalize().as_bytes())
}

fn secondary_scope_hash(readable: &[[u8; 32]], readable_target: bool) -> [u8; 32] {
    let mut h = blake3::Hasher::new_derive_key(SECONDARY_SCOPE_DOMAIN);
    h.update(&[u8::from(readable_target)]);
    h.update(&(readable.len() as u64).to_be_bytes());
    for g in readable {
        h.update(g);
    }
    *h.finalize().as_bytes()
}

fn execute_scoped_secondary<T>(
    index: &GraphIndex,
    policy: &dyn GraphReadPolicy,
    target_graph: [u8; 32],
    kind: SecondaryKind,
    digest: [u8; 32],
    after: Option<&[u8]>,
    limit: usize,
    scan: impl FnOnce(
        &GraphReadSession<'_>,
        Option<&Continuation>,
    ) -> Result<SecondaryScanPage<T>, IndexError>,
) -> Result<PolicySecondaryPage<T>, QueryError> {
    if limit == 0 || limit > ROW_CEILING {
        return Err(IndexError::LimitOutOfRange(limit).into());
    }
    let readable_target = policy.may_read(&LogicalGraphId::new(target_graph));
    if !readable_target && policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
        return Err(QueryError::UnauthorizedGraph);
    }
    let session = index.open_read_session()?;
    let readable = session.readable_graphs(policy)?;
    let anchor = secondary_snapshot_anchor(&session, &readable, kind)?;
    let scope = secondary_scope_hash(&readable, readable_target);
    let policy_epoch = policy.authority_generation();
    let cont = match after {
        Some(bytes) => {
            let c = check_keyset_v2_cursor(bytes, &digest, &anchor, policy_epoch, &scope)?;
            if c.last_key.is_empty() {
                return Err(QueryError::CursorMismatch);
            }
            Some(Continuation::from_bytes(c.last_key))
        }
        None => None,
    };
    if !readable_target {
        return Ok(PolicySecondaryPage {
            rows: Vec::new(),
            next_cursor: None,
            cost: ScanCost::default(),
        });
    }
    let page = scan(&session, cont.as_ref())?;
    let next_cursor = page.next.map(|c| {
        KeysetCursorV2 {
            query_digest: digest,
            snapshot_anchor: anchor,
            policy_epoch,
            cap_scope_hash: scope,
            last_key: c.as_bytes().to_vec(),
        }
        .encode()
    });
    Ok(PolicySecondaryPage {
        rows: page.rows,
        next_cursor,
        cost: page.cost,
    })
}

/// Executes [`TypeTimeQuery`] with `GraphReadPolicy`, `LowDisclosure`, and `KeysetCursorV2`.
///
/// # Errors
///
/// [`QueryError`] on invalid limit, unauthorized graph, bad/expired cursor, or index error.
pub fn execute_type_time(
    query: &TypeTimeQuery,
    index: &GraphIndex,
    policy: &dyn GraphReadPolicy,
    after: Option<&[u8]>,
    limit: usize,
) -> Result<PolicySecondaryPage<TypeTimeEntry>, QueryError> {
    let mut h = blake3::Hasher::new_derive_key(TYPE_TIME_DOMAIN);
    h.update(&query.graph);
    h.update(&(query.type_tag.len() as u64).to_be_bytes());
    h.update(&query.type_tag);
    h.update(&[u8::from(query.time_start.is_some())]);
    if let Some(s) = query.time_start {
        h.update(&s.to_be_bytes());
    }
    h.update(&[u8::from(query.time_end.is_some())]);
    if let Some(e) = query.time_end {
        h.update(&e.to_be_bytes());
    }
    h.update(&[match query.direction {
        crate::graph_index::ScanDirection::Asc => 0,
        crate::graph_index::ScanDirection::Desc => 1,
    }]);
    h.update(&[u8::from(query.include_retracted)]);
    execute_scoped_secondary(
        index,
        policy,
        query.graph,
        SecondaryKind::TypeTime,
        *h.finalize().as_bytes(),
        after,
        limit,
        |s, c| s.scan_type_time(query, c, limit),
    )
}

/// Executes [`AuthorSeqQuery`] with `GraphReadPolicy`, `LowDisclosure`, and `KeysetCursorV2`.
///
/// # Errors
///
/// [`QueryError`] on invalid limit, unauthorized graph, bad/expired cursor, or index error.
pub fn execute_author_seq(
    query: &AuthorSeqQuery,
    index: &GraphIndex,
    policy: &dyn GraphReadPolicy,
    after: Option<&[u8]>,
    limit: usize,
) -> Result<PolicySecondaryPage<AuthorSeqEntry>, QueryError> {
    let mut h = blake3::Hasher::new_derive_key(AUTHOR_SEQ_DOMAIN);
    h.update(&query.graph);
    h.update(&query.author_pk);
    h.update(&[u8::from(query.seq_start.is_some())]);
    if let Some(s) = query.seq_start {
        h.update(&s.to_be_bytes());
    }
    h.update(&[u8::from(query.seq_end.is_some())]);
    if let Some(e) = query.seq_end {
        h.update(&e.to_be_bytes());
    }
    h.update(&[match query.direction {
        crate::graph_index::ScanDirection::Asc => 0,
        crate::graph_index::ScanDirection::Desc => 1,
    }]);
    h.update(&[u8::from(query.include_retracted)]);
    execute_scoped_secondary(
        index,
        policy,
        query.graph,
        SecondaryKind::AuthorSeq,
        *h.finalize().as_bytes(),
        after,
        limit,
        |s, c| s.scan_author_seq(query, c, limit),
    )
}

/// Executes [`Willow3dQuery`] with `GraphReadPolicy`, `LowDisclosure`, and `KeysetCursorV2`.
///
/// # Errors
///
/// [`QueryError`] on invalid limit, unauthorized namespace, bad/expired cursor, or index error.
pub fn execute_willow_3d(
    query: &Willow3dQuery,
    index: &GraphIndex,
    policy: &dyn GraphReadPolicy,
    after: Option<&[u8]>,
    limit: usize,
) -> Result<PolicySecondaryPage<WillowEntry>, QueryError> {
    let mut h = blake3::Hasher::new_derive_key(WILLOW_3D_DOMAIN);
    h.update(&query.namespace_id);
    match query.subspace_id {
        Some(sub) => {
            h.update(&[1]);
            h.update(&sub);
        }
        None => {
            h.update(&[0]);
        }
    }
    h.update(&(query.path_prefix.len() as u64).to_be_bytes());
    h.update(&query.path_prefix);
    h.update(&[u8::from(query.exact_path)]);
    h.update(&[u8::from(query.time_start.is_some())]);
    if let Some(s) = query.time_start {
        h.update(&s.to_be_bytes());
    }
    h.update(&[u8::from(query.time_end.is_some())]);
    if let Some(e) = query.time_end {
        h.update(&e.to_be_bytes());
    }
    h.update(&[u8::from(query.include_retracted)]);
    execute_scoped_secondary(
        index,
        policy,
        query.namespace_id,
        SecondaryKind::Willow3d,
        *h.finalize().as_bytes(),
        after,
        limit,
        |s, c| s.scan_willow_3d(query, c, limit),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod regression_tests {
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicU64, Ordering};

    use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
    use id_core::graph::cursor::Cursor;
    use id_core::graph::query::{
        ByteTriplePattern, DisclosureProfile, GraphReadPolicy, Profile, Query as CoreQuery,
        TermPattern, TriplePattern, TriplePatternSource, Variable, run_with_source,
    };
    use id_core::graph::term::Term;
    use id_core::id_shape::HashProfile;
    use id_core::signed_envelope::LogicalGraphId;

    use crate::graph_index::{
        AssertionKey, AuthorSeqEntry, AuthorSeqQuery, GraphIndex, IndexBatch, IndexedTriple,
        RetractionEntry, ScanDirection, TypeTimeEntry, TypeTimeQuery, Willow3dQuery, WillowEntry,
    };

    use super::{
        GraphJoinIR, QueryError, execute_author_seq, execute_type_time, execute_willow_3d,
        run_core_query,
    };

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);
    fn tmp_path(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "id-graph-ir-reg-{tag}-{}-{}.redb",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ))
    }
    fn term(s: &str) -> Term {
        Term::typed(1, s.as_bytes().to_vec())
    }
    fn idx(rec: u8, idx_pos: u32, g: [u8; 32], s: &str, p: &str, o: &str) -> IndexedTriple {
        IndexedTriple {
            key: AssertionKey {
                record: [rec; 32],
                index: idx_pos,
            },
            graph: g,
            subject: term(s).to_bytes().unwrap(),
            predicate: term(p).to_bytes().unwrap(),
            object: term(o).to_bytes().unwrap(),
        }
    }
    struct Pol(BTreeSet<[u8; 32]>, u64, DisclosureProfile);
    impl GraphReadPolicy for Pol {
        fn may_read(&self, g: &LogicalGraphId) -> bool {
            self.0.contains(g.as_bytes())
        }
        fn authority_generation(&self) -> u64 {
            self.1
        }
        fn disclosure_profile(&self) -> DisclosureProfile {
            self.2
        }
    }

    /// Regression test (Wave 1 Reviewer 2 Finding 1 / Challenger 1 FAIL-4 / Challenger 2 FAIL-3):
    /// secondary cursors must fail closed with CursorExpired on secondary mutations, prune,
    /// secondary-only retractions, and secondary-only graph revocation under LowDisclosure.
    #[test]
    fn secondary_cursors_expire_on_mutations_retractions_and_revocation() {
        let g1 = [1u8; 32];
        let path = tmp_path("sec");
        let index = GraphIndex::open(&path).unwrap();
        index
            .rebuild_all(IndexBatch {
                type_time: vec![
                    TypeTimeEntry {
                        graph: g1,
                        type_tag: b"t".to_vec(),
                        created_or_seq: 10,
                        subject_id: b"a".to_vec(),
                        key: AssertionKey {
                            record: [1; 32],
                            index: 0,
                        },
                        summary_bytes: b"s1".to_vec(),
                    },
                    TypeTimeEntry {
                        graph: g1,
                        type_tag: b"t".to_vec(),
                        created_or_seq: 20,
                        subject_id: b"b".to_vec(),
                        key: AssertionKey {
                            record: [2; 32],
                            index: 0,
                        },
                        summary_bytes: b"s2".to_vec(),
                    },
                ],
                author_seq: vec![
                    AuthorSeqEntry {
                        graph: g1,
                        author_pk: [7; 32],
                        seq: 1,
                        key: AssertionKey {
                            record: [3; 32],
                            index: 0,
                        },
                    },
                    AuthorSeqEntry {
                        graph: g1,
                        author_pk: [7; 32],
                        seq: 3,
                        key: AssertionKey {
                            record: [4; 32],
                            index: 0,
                        },
                    },
                ],
                willow_3d: vec![
                    WillowEntry {
                        namespace_id: g1,
                        subspace_id: [8; 32],
                        path: b"a".to_vec(),
                        timestamp: 10,
                        record: [5; 32],
                        payload_digest: [1; 32],
                        payload_len: 1,
                        auth_ref: [1; 32],
                    },
                    WillowEntry {
                        namespace_id: g1,
                        subspace_id: [8; 32],
                        path: b"b".to_vec(),
                        timestamp: 20,
                        record: [6; 32],
                        payload_digest: [2; 32],
                        payload_len: 2,
                        auth_ref: [2; 32],
                    },
                    WillowEntry {
                        namespace_id: g1,
                        subspace_id: [8; 32],
                        path: b"c".to_vec(),
                        timestamp: 30,
                        record: [7; 32],
                        payload_digest: [3; 32],
                        payload_len: 3,
                        auth_ref: [3; 32],
                    },
                ],
                ..IndexBatch::default()
            })
            .unwrap();
        let allow = Pol(BTreeSet::from([g1]), 1, DisclosureProfile::LowDisclosure);
        let deny = Pol(BTreeSet::new(), 1, DisclosureProfile::LowDisclosure);

        let ttq = TypeTimeQuery {
            graph: g1,
            type_tag: b"t".to_vec(),
            time_start: None,
            time_end: None,
            direction: ScanDirection::Asc,
            include_retracted: false,
        };
        let tt_cur = execute_type_time(&ttq, &index, &allow, None, 1)
            .unwrap()
            .next_cursor
            .unwrap();
        assert!(matches!(
            execute_type_time(&ttq, &index, &deny, Some(&tt_cur), 1),
            Err(QueryError::CursorExpired)
        ));
        index
            .append_type_time([TypeTimeEntry {
                graph: g1,
                type_tag: b"t".to_vec(),
                created_or_seq: 15,
                subject_id: b"m".to_vec(),
                key: AssertionKey {
                    record: [9; 32],
                    index: 0,
                },
                summary_bytes: b"sm".to_vec(),
            }])
            .unwrap();
        assert!(matches!(
            execute_type_time(&ttq, &index, &allow, Some(&tt_cur), 1),
            Err(QueryError::CursorExpired)
        ));

        let asq = AuthorSeqQuery {
            graph: g1,
            author_pk: [7; 32],
            seq_start: None,
            seq_end: None,
            direction: ScanDirection::Asc,
            include_retracted: false,
        };
        let as_cur = execute_author_seq(&asq, &index, &allow, None, 1)
            .unwrap()
            .next_cursor
            .unwrap();
        index
            .append_author_seq([AuthorSeqEntry {
                graph: g1,
                author_pk: [7; 32],
                seq: 2,
                key: AssertionKey {
                    record: [10; 32],
                    index: 0,
                },
            }])
            .unwrap();
        assert!(matches!(
            execute_author_seq(&asq, &index, &allow, Some(&as_cur), 1),
            Err(QueryError::CursorExpired)
        ));

        let wq = Willow3dQuery {
            namespace_id: g1,
            subspace_id: None,
            path_prefix: Vec::new(),
            exact_path: false,
            time_start: None,
            time_end: None,
            include_retracted: false,
        };
        let w_cur = execute_willow_3d(&wq, &index, &allow, None, 1)
            .unwrap()
            .next_cursor
            .unwrap();
        assert_eq!(
            index
                .prune_willow_prefix(g1, None, b"b", false, 25)
                .unwrap(),
            1
        );
        assert!(matches!(
            execute_willow_3d(&wq, &index, &allow, Some(&w_cur), 1),
            Err(QueryError::CursorExpired)
        ));

        let tt_cur2 = execute_type_time(&ttq, &index, &allow, None, 1)
            .unwrap()
            .next_cursor
            .unwrap();
        index
            .retract(RetractionEntry::assertion(
                g1,
                AssertionKey {
                    record: [2; 32],
                    index: 0,
                },
                [99; 32],
            ))
            .unwrap();
        assert!(matches!(
            execute_type_time(&ttq, &index, &allow, Some(&tt_cur2), 1),
            Err(QueryError::CursorExpired)
        ));

        drop(index);
        let _ = std::fs::remove_file(path);
    }

    /// Regression test (Wave 1 Challenger 1 PROBE 2A + Challenger 2 case_b/case_c/FAIL-7):
    /// colliding (graph, record, index) rows paginate completely in GraphJoinIR and run_with_source,
    /// and forged non-RawBlake3_256 HashProfile tags are rejected as CursorMismatch.
    #[test]
    #[expect(clippy::panic)]
    fn colliding_assertion_keys_paginate_completely_and_forged_tag_rejected() {
        let g1 = [1u8; 32];
        let s = Variable::new("s").unwrap();
        let o = Variable::new("o").unwrap();
        let pol = Pol(BTreeSet::from([g1]), 1, DisclosureProfile::LowDisclosure);

        // PROBE 2A: [t1, t2, t3] where t1 and t2 share (g1, [5;32], 0).
        let path = tmp_path("col-a");
        let index = GraphIndex::open(&path).unwrap();
        index
            .rebuild([
                idx(5, 0, g1, "s00", "p", "v"),
                idx(5, 0, g1, "s01", "p", "v"),
                idx(6, 0, g1, "s99", "p", "v"),
            ])
            .unwrap();
        let q = CoreQuery {
            patterns: vec![TriplePattern {
                graph: Some(LogicalGraphId::new(g1)),
                subject: Some(TermPattern::Var(s.clone())),
                predicate: Some(TermPattern::Exact(term("p"))),
                object: Some(TermPattern::Exact(term("v"))),
            }],
            projection: vec![s.clone()],
            limit: Some(1),
            cursor: None,
        };
        let (mut ir_rows, mut ir_iters, mut cur) = (Vec::new(), 0usize, None);
        loop {
            let mut qq = q.clone();
            qq.cursor = cur;
            let page = run_core_query(&qq, &index, &pol, &Profile::INITIAL).unwrap();
            ir_iters += 1;
            ir_rows.extend(page.rows.into_iter().map(|r| r.values[0].clone()));
            match page.next_cursor {
                Some(c) => cur = Some(c),
                None => break,
            }
        }
        assert_eq!(ir_rows.len(), 3);
        assert_eq!(ir_iters, 3);

        let session = index.open_read_session().unwrap();
        let (mut src_rows, mut src_iters, mut cur) = (Vec::new(), 0usize, None);
        loop {
            let mut qq = q.clone();
            qq.cursor = cur;
            let page = run_with_source(&qq, &session, &pol, &Profile::INITIAL).unwrap();
            src_iters += 1;
            src_rows.extend(page.rows.into_iter().map(|r| r.values[0].clone()));
            match page.next_cursor {
                Some(c) => cur = Some(c),
                None => break,
            }
        }
        assert_eq!(src_rows.len(), 3);
        assert_eq!(src_iters, 3);
        drop(session);
        drop(index);
        let _ = std::fs::remove_file(path);

        // case_b & case_c
        for (tag, a, b) in [
            ("case-b", ("a", "p", "z"), ("z", "p", "a")),
            ("case-c", ("m", "p", "9"), ("m", "p", "0")),
        ] {
            let path = tmp_path(tag);
            let index = GraphIndex::open(&path).unwrap();
            index
                .rebuild([idx(1, 0, g1, a.0, a.1, a.2), idx(1, 0, g1, b.0, b.1, b.2)])
                .unwrap();
            let q = CoreQuery {
                patterns: vec![TriplePattern {
                    graph: Some(LogicalGraphId::new(g1)),
                    subject: Some(TermPattern::Var(s.clone())),
                    predicate: Some(TermPattern::Exact(term("p"))),
                    object: Some(TermPattern::Var(o.clone())),
                }],
                projection: vec![s.clone(), o.clone()],
                limit: Some(1),
                cursor: None,
            };
            let (mut rows, mut cur) = (0usize, None);
            loop {
                let mut qq = q.clone();
                qq.cursor = cur;
                let page = GraphJoinIR::new(qq)
                    .unwrap()
                    .execute(&index, &pol, &Profile::INITIAL)
                    .unwrap();
                rows += page.rows.len();
                match page.next_cursor {
                    Some(c) => cur = Some(c),
                    None => break,
                }
            }
            assert_eq!(rows, 2, "{tag} dropped a colliding row");
            drop(index);
            let _ = std::fs::remove_file(path);
        }

        // Forged HashProfile::AtlasChunkSha256Utf8 tag bypass (PROBE 2D / FAIL-7)
        let path = tmp_path("tag");
        let index = GraphIndex::open(&path).unwrap();
        index
            .rebuild([idx(1, 0, g1, "a", "p", "1"), idx(2, 0, g1, "b", "p", "2")])
            .unwrap();
        let q = CoreQuery {
            patterns: vec![TriplePattern {
                graph: Some(LogicalGraphId::new(g1)),
                subject: Some(TermPattern::Var(s.clone())),
                predicate: Some(TermPattern::Exact(term("p"))),
                object: Some(TermPattern::Var(o)),
            }],
            projection: vec![s],
            limit: Some(1),
            cursor: None,
        };
        let p1 = run_core_query(&q, &index, &pol, &Profile::INITIAL).unwrap();
        let Value::Array(mut fields) =
            decode_canonical(p1.next_cursor.unwrap().as_bytes()).unwrap()
        else {
            panic!("expected array");
        };
        if let Value::Array(ref mut refs) = fields[5]
            && let Value::Array(ref mut aref) = refs[0]
        {
            aref[1] = Value::UInt(u64::from(HashProfile::AtlasChunkSha256Utf8.tag()));
        }
        let mut forged = q;
        forged.cursor = Some(Cursor::from_bytes(
            encode_canonical(&Value::Array(fields)).unwrap(),
        ));
        assert!(matches!(
            run_core_query(&forged, &index, &pol, &Profile::INITIAL),
            Err(QueryError::CursorMismatch)
        ));
        drop(index);
        let _ = std::fs::remove_file(path);
    }

    /// Regression test (Wave 1 Reviewer 2 Finding 4 + Challenger 1 Minor Note 7):
    /// dfs_join charges retracted prefix rows against max_steps, and scan_pattern
    /// avoids double-counting chunk-boundary lookahead rows (n=2000, lim=2000 -> 2000).
    #[test]
    fn dfs_join_charges_retracted_rows_and_scan_pattern_exact_chunk_cost() {
        let g1 = [1u8; 32];
        let path = tmp_path("budget");
        let index = GraphIndex::open(&path).unwrap();
        let mut triples = Vec::new();
        let mut retractions = Vec::new();
        for i in 0u32..50 {
            let s = format!("a{i:03}");
            let r = [(i + 1) as u8; 32];
            triples.push(IndexedTriple {
                key: AssertionKey {
                    record: r,
                    index: 0,
                },
                graph: g1,
                subject: term(&s).to_bytes().unwrap(),
                predicate: term("p").to_bytes().unwrap(),
                object: term("v").to_bytes().unwrap(),
            });
            retractions.push(RetractionEntry::assertion(
                g1,
                AssertionKey {
                    record: r,
                    index: 0,
                },
                [99; 32],
            ));
        }
        triples.push(idx(200, 0, g1, "z999", "p", "v"));
        index
            .rebuild_all(IndexBatch {
                triples,
                retractions,
                ..IndexBatch::default()
            })
            .unwrap();

        let s = Variable::new("s").unwrap();
        let q = CoreQuery {
            patterns: vec![TriplePattern {
                graph: Some(LogicalGraphId::new(g1)),
                subject: Some(TermPattern::Var(s.clone())),
                predicate: Some(TermPattern::Exact(term("p"))),
                object: Some(TermPattern::Exact(term("v"))),
            }],
            projection: vec![s],
            limit: Some(1),
            cursor: None,
        };
        let pol = Pol(BTreeSet::from([g1]), 1, DisclosureProfile::LowDisclosure);
        let tight = Profile {
            page_default: 1,
            row_ceiling: 10,
            max_steps: 10,
        };
        assert!(matches!(
            run_core_query(&q, &index, &pol, &tight),
            Err(QueryError::BudgetExceeded { .. })
        ));
        drop(index);
        let _ = std::fs::remove_file(path);

        let path2 = tmp_path("chunk-cost");
        let index2 = GraphIndex::open(&path2).unwrap();
        let mut rows2 = Vec::with_capacity(2000);
        for i in 0u32..2000 {
            let mut rec = [0u8; 32];
            rec[..4].copy_from_slice(&i.to_be_bytes());
            rows2.push(IndexedTriple {
                key: AssertionKey {
                    record: rec,
                    index: 0,
                },
                graph: g1,
                subject: term(&format!("s{i:04}")).to_bytes().unwrap(),
                predicate: term("p").to_bytes().unwrap(),
                object: term("v").to_bytes().unwrap(),
            });
        }
        index2.rebuild(rows2).unwrap();
        let session = index2.open_read_session().unwrap();
        let page = session
            .scan_pattern(
                &ByteTriplePattern {
                    graph: Some(g1),
                    subject: None,
                    predicate: None,
                    object: None,
                },
                &pol,
                None,
                2000,
            )
            .unwrap();
        assert_eq!(page.rows.len(), 2000);
        assert_eq!(page.scanned_steps, 2000);
        assert!(page.next_after.is_none());
        drop(session);
        drop(index2);
        let _ = std::fs::remove_file(path2);
    }

    /// M8 (#27690): intermediate-row cap is separate from `profile.max_steps`,
    /// rejects 0 and values above `HARD_MAX_INTERMEDIATE_ROWS`, and fails cleanly
    /// with `IntermediateRowsExceeded` on the exact boundary.
    ///
    /// Oracle: exact count of matched non-final pattern rows (fanout tree).
    #[test]
    fn graph_join_ir_intermediate_row_cap_validation_and_exhaustion() {
        let g1 = [7u8; 32];
        let path = tmp_path("inter-cap");
        let index = GraphIndex::open(&path).unwrap();
        let mut rows = Vec::new();
        // 5 nodes at depth 0: (r, p1, m_i), each linking to 3 leaves: (m_i, p2, l_ij)
        for i in 0u8..5 {
            rows.push(idx(i + 1, 0, g1, "r", "p1", &format!("m{i}")));
            for j in 0u8..3 {
                rows.push(idx(
                    50 + i * 3 + j,
                    0,
                    g1,
                    &format!("m{i}"),
                    "p2",
                    &format!("l{i}_{j}"),
                ));
            }
        }
        index.rebuild(rows).unwrap();

        let a = Variable::new("a").unwrap();
        let b = Variable::new("b").unwrap();
        let q = CoreQuery {
            patterns: vec![
                TriplePattern {
                    graph: Some(LogicalGraphId::new(g1)),
                    subject: Some(TermPattern::Exact(term("r"))),
                    predicate: Some(TermPattern::Exact(term("p1"))),
                    object: Some(TermPattern::Var(a.clone())),
                },
                TriplePattern {
                    graph: Some(LogicalGraphId::new(g1)),
                    subject: Some(TermPattern::Var(a)),
                    predicate: Some(TermPattern::Exact(term("p2"))),
                    object: Some(TermPattern::Var(b.clone())),
                },
            ],
            projection: vec![b],
            limit: Some(100),
            cursor: None,
        };
        let pol = Pol(BTreeSet::from([g1]), 1, DisclosureProfile::LowDisclosure);

        // Bounds validation
        assert!(matches!(
            GraphJoinIR::new(q.clone())
                .unwrap()
                .with_max_intermediate_rows(0),
            Err(QueryError::InvalidPattern(_))
        ));
        assert!(matches!(
            GraphJoinIR::new(q.clone())
                .unwrap()
                .with_max_intermediate_rows(super::HARD_MAX_INTERMEDIATE_ROWS + 1),
            Err(QueryError::InvalidPattern(_))
        ));

        // Exact boundary: 5 intermediate matches at depth 0; cap=5 succeeds, cap=4 fails.
        let ok_page = GraphJoinIR::new(q.clone())
            .unwrap()
            .with_max_intermediate_rows(5)
            .unwrap()
            .execute(&index, &pol, &Profile::INITIAL)
            .unwrap();
        assert_eq!(ok_page.rows.len(), 15);
        assert!(ok_page.complete);

        let err = GraphJoinIR::new(q)
            .unwrap()
            .with_max_intermediate_rows(4)
            .unwrap()
            .execute(&index, &pol, &Profile::INITIAL);
        assert!(matches!(
            err,
            Err(QueryError::IntermediateRowsExceeded { rows: 5, limit: 4 })
        ));
        assert_eq!(err.unwrap_err().class(), "intermediate_rows_exceeded");

        drop(index);
        let _ = std::fs::remove_file(path);
    }

    /// M8 (#27690): sorted `GraphJoinIR` bounds its candidate buffer, rejects
    /// unbound sort variables, breaks ties deterministically across all bound
    /// variables (including unprojected ones), and isolates v5 cursors from
    /// unsorted v3 cursors, sort changes, query changes, epochs, and mutations.
    ///
    /// Oracle: brute-force in-memory sorted reference rows.
    #[test]
    fn graph_join_ir_sorted_pagination_cap_and_cursor_isolation() {
        let g1 = [9u8; 32];
        let path = tmp_path("sorted-join");
        let index = GraphIndex::open(&path).unwrap();
        // (subject, score, tag) — duplicate scores force tie-breaking on subject & unprojected tag.
        let data = [
            ("s3", "20", "z"),
            ("s1", "20", "b"),
            ("s1", "20", "a"),
            ("s4", "10", "m"),
            ("s2", "30", "k"),
            ("s5", "10", "a"),
        ];
        let mut triples = Vec::new();
        for (i, (s, score, tag)) in data.iter().enumerate() {
            let rec = (i as u8) + 1;
            triples.push(idx(rec, 0, g1, s, "score", score));
            triples.push(idx(rec, 1, g1, s, "tag", tag));
        }
        // Extra duplicate-free pairing note: above gives s1 two tags ("a","b") and two score assertions.
        index.rebuild(triples).unwrap();

        let s = Variable::new("s").unwrap();
        let score = Variable::new("score").unwrap();
        let tag = Variable::new("tag").unwrap();
        let q = CoreQuery {
            patterns: vec![
                TriplePattern {
                    graph: Some(LogicalGraphId::new(g1)),
                    subject: Some(TermPattern::Var(s.clone())),
                    predicate: Some(TermPattern::Exact(term("score"))),
                    object: Some(TermPattern::Var(score)),
                },
                TriplePattern {
                    graph: Some(LogicalGraphId::new(g1)),
                    subject: Some(TermPattern::Var(s.clone())),
                    predicate: Some(TermPattern::Exact(term("tag"))),
                    object: Some(TermPattern::Var(tag)),
                },
            ],
            // Intentionally omit `score` and `tag` from projection to prove full-binding tie-breaking.
            projection: vec![s],
            limit: Some(2),
            cursor: None,
        };
        let pol = Pol(BTreeSet::from([g1]), 7, DisclosureProfile::LowDisclosure);

        // Unbound sort variable rejected.
        assert!(matches!(
            GraphJoinIR::new(q.clone())
                .unwrap()
                .with_sort(super::JoinSortSpec::new(
                    "missing",
                    super::SortDirection::Asc
                )),
            Err(QueryError::InvalidPattern(_))
        ));

        // Expected oracle rows: join has 2 triples for s1's score × 2 tags = 4 rows for s1, + 4 others = 8 total.
        let mut expected: Vec<(
            Vec<u8>,
            std::collections::BTreeMap<String, Vec<u8>>,
            [u8; 32],
            u32,
            [u8; 32],
            u32,
            String,
        )> = Vec::new();
        for (i1, (s1, sc1, _)) in data.iter().enumerate() {
            for (i2, (s2, _, tg2)) in data.iter().enumerate() {
                if s1 == s2 {
                    let mut bm = std::collections::BTreeMap::new();
                    bm.insert("s".to_owned(), term(s1).to_bytes().unwrap());
                    bm.insert("score".to_owned(), term(sc1).to_bytes().unwrap());
                    bm.insert("tag".to_owned(), term(tg2).to_bytes().unwrap());
                    expected.push((
                        term(sc1).to_bytes().unwrap(),
                        bm,
                        [(i1 as u8) + 1; 32],
                        0,
                        [(i2 as u8) + 1; 32],
                        1,
                        (*s1).to_owned(),
                    ));
                }
            }
        }
        assert_eq!(expected.len(), 8);

        // Buffer cap: cap=7 fails with IntermediateRowsExceeded, cap=8 succeeds.
        let sort_desc = super::JoinSortSpec::new("score", super::SortDirection::Desc);
        let cap_err = GraphJoinIR::new(q.clone())
            .unwrap()
            .with_sort(sort_desc.clone())
            .unwrap()
            .with_max_intermediate_rows(7)
            .unwrap()
            .execute(&index, &pol, &Profile::INITIAL);
        assert!(matches!(
            cap_err,
            Err(QueryError::IntermediateRowsExceeded { .. })
        ));

        // Paginate Desc and Asc and compare against oracle.
        for dir in [super::SortDirection::Asc, super::SortDirection::Desc] {
            let mut oracle = expected.clone();
            oracle.sort_by(|a, b| {
                let p = match dir {
                    super::SortDirection::Asc => a.0.cmp(&b.0),
                    super::SortDirection::Desc => b.0.cmp(&a.0),
                };
                p.then_with(|| a.1.cmp(&b.1))
                    .then_with(|| (a.2, a.3, a.4, a.5).cmp(&(b.2, b.3, b.4, b.5)))
            });
            let oracle_vals: Vec<Term> = oracle.iter().map(|r| term(&r.6)).collect();

            let spec = super::JoinSortSpec::new("score", dir);
            let mut got = Vec::new();
            let mut cur = None;
            let mut first_cursor = None;
            loop {
                let mut qp = q.clone();
                qp.cursor = cur;
                let page = GraphJoinIR::new(qp)
                    .unwrap()
                    .with_sort(spec.clone())
                    .unwrap()
                    .with_max_intermediate_rows(8)
                    .unwrap()
                    .execute(&index, &pol, &Profile::INITIAL)
                    .unwrap();
                assert_eq!(page.complete, page.next_cursor.is_none());
                got.extend(page.rows.into_iter().map(|r| r.values[0].clone()));
                if first_cursor.is_none() {
                    first_cursor.clone_from(&page.next_cursor);
                }
                match page.next_cursor {
                    Some(c) => cur = Some(c),
                    None => break,
                }
            }
            assert_eq!(got, oracle_vals, "sorted pagination drifted for {dir:?}");

            // Cursor isolation checks on first_cursor (v5).
            let v5 = first_cursor.unwrap();
            let mut q_with_v5 = q.clone();
            q_with_v5.cursor = Some(v5.clone());

            // v5 cursor refused by unsorted query.
            assert!(matches!(
                GraphJoinIR::new(q_with_v5.clone()).unwrap().execute(
                    &index,
                    &pol,
                    &Profile::INITIAL
                ),
                Err(QueryError::CursorMismatch)
            ));

            // v5 cursor refused when sort direction flips.
            let other_dir = match dir {
                super::SortDirection::Asc => super::SortDirection::Desc,
                super::SortDirection::Desc => super::SortDirection::Asc,
            };
            assert!(matches!(
                GraphJoinIR::new(q_with_v5.clone())
                    .unwrap()
                    .with_sort(super::JoinSortSpec::new("score", other_dir))
                    .unwrap()
                    .execute(&index, &pol, &Profile::INITIAL),
                Err(QueryError::CursorMismatch)
            ));

            // v5 cursor refused when policy epoch changes.
            let pol_bumped = Pol(BTreeSet::from([g1]), 8, DisclosureProfile::LowDisclosure);
            assert!(matches!(
                GraphJoinIR::new(q_with_v5)
                    .unwrap()
                    .with_sort(spec)
                    .unwrap()
                    .execute(&index, &pol_bumped, &Profile::INITIAL),
                Err(QueryError::CursorExpired)
            ));
        }

        // Unsorted v3 cursor refused by sorted query.
        let v3 = GraphJoinIR::new(q.clone())
            .unwrap()
            .execute(&index, &pol, &Profile::INITIAL)
            .unwrap()
            .next_cursor
            .unwrap();
        let mut q_with_v3 = q.clone();
        q_with_v3.cursor = Some(v3);
        assert!(matches!(
            GraphJoinIR::new(q_with_v3)
                .unwrap()
                .with_sort(sort_desc.clone())
                .unwrap()
                .execute(&index, &pol, &Profile::INITIAL),
            Err(QueryError::CursorMismatch)
        ));

        // Mutating index expires sorted v5 cursor.
        let v5_before = GraphJoinIR::new(q.clone())
            .unwrap()
            .with_sort(sort_desc.clone())
            .unwrap()
            .execute(&index, &pol, &Profile::INITIAL)
            .unwrap()
            .next_cursor
            .unwrap();
        let mut mutated = Vec::new();
        mutated.push(idx(99, 0, g1, "s9", "score", "99"));
        mutated.push(idx(99, 1, g1, "s9", "tag", "z"));
        for (i, (s_v, sc_v, tg_v)) in data.iter().enumerate() {
            let rec = (i as u8) + 1;
            mutated.push(idx(rec, 0, g1, s_v, "score", sc_v));
            mutated.push(idx(rec, 1, g1, s_v, "tag", tg_v));
        }
        index.rebuild(mutated).unwrap();
        let mut q_stale = q;
        q_stale.cursor = Some(v5_before);
        assert!(matches!(
            GraphJoinIR::new(q_stale)
                .unwrap()
                .with_sort(sort_desc)
                .unwrap()
                .execute(&index, &pol, &Profile::INITIAL),
            Err(QueryError::CursorExpired)
        ));

        drop(index);
        let _ = std::fs::remove_file(path);
    }

    /// M8 (#27690) regression test (Challenger w4_1): tampered v5 cursor with
    /// `after_count == candidates.len()` (never legitimately emitted) must fail
    /// closed with `CursorMismatch`, while an unpaged empty sorted query succeeds.
    ///
    /// Oracle: cursor emitter only sets `next_after = end` when `end < candidates.len()`.
    #[test]
    #[expect(clippy::panic)]
    fn sorted_cursor_rejects_end_of_stream_after_count_and_allows_empty_unpaged() {
        let g1 = [13u8; 32];
        let path = tmp_path("sorted-eos-cursor");
        let index = GraphIndex::open(&path).unwrap();
        let triples = vec![
            idx(1, 0, g1, "n1", "score", "10"),
            idx(2, 0, g1, "n2", "score", "20"),
            idx(3, 0, g1, "n3", "score", "30"),
            idx(4, 0, g1, "n4", "score", "40"),
        ];
        index.rebuild(triples).unwrap();

        let s = Variable::new("s").unwrap();
        let score = Variable::new("score").unwrap();
        let q = CoreQuery {
            patterns: vec![TriplePattern {
                graph: Some(LogicalGraphId::new(g1)),
                subject: Some(TermPattern::Var(s.clone())),
                predicate: Some(TermPattern::Exact(term("score"))),
                object: Some(TermPattern::Var(score)),
            }],
            projection: vec![s.clone()],
            limit: Some(2),
            cursor: None,
        };
        let pol = Pol(BTreeSet::from([g1]), 1, DisclosureProfile::LowDisclosure);
        let sort = super::JoinSortSpec::new("score", super::SortDirection::Asc);

        let page1 = GraphJoinIR::new(q.clone())
            .unwrap()
            .with_sort(sort.clone())
            .unwrap()
            .execute(&index, &pol, &Profile::INITIAL)
            .unwrap();
        assert_eq!(page1.rows.len(), 2);
        let v5 = page1.next_cursor.expect("page 1 must emit cursor");

        let Value::Array(base_items) = decode_canonical(v5.as_bytes()).unwrap() else {
            panic!("expected canonical CBOR array for v5 cursor");
        };
        assert_eq!(base_items.len(), 6);
        assert_eq!(base_items[5], Value::UInt(2));

        // Tamper after_count to 0, 4 (== candidates.len()), and 5 (> candidates.len()).
        for bad_after in [0u64, 4u64, 5u64] {
            let mut items = base_items.clone();
            items[5] = Value::UInt(bad_after);
            let mut forged = q.clone();
            forged.cursor = Some(Cursor::from_bytes(
                encode_canonical(&Value::Array(items)).unwrap(),
            ));
            let err = GraphJoinIR::new(forged)
                .unwrap()
                .with_sort(sort.clone())
                .unwrap()
                .execute(&index, &pol, &Profile::INITIAL);
            assert!(
                matches!(err, Err(QueryError::CursorMismatch)),
                "expected CursorMismatch for after_count={bad_after}, got {err:?}"
            );
        }

        // Empty result set with cursor: None must still succeed with complete=true.
        let empty_q = CoreQuery {
            patterns: vec![TriplePattern {
                graph: Some(LogicalGraphId::new(g1)),
                subject: Some(TermPattern::Var(s.clone())),
                predicate: Some(TermPattern::Exact(term("missing_pred"))),
                object: Some(TermPattern::Var(Variable::new("o").unwrap())),
            }],
            projection: vec![s],
            limit: Some(2),
            cursor: None,
        };
        let empty_page = GraphJoinIR::new(empty_q)
            .unwrap()
            .with_sort(super::JoinSortSpec::new("o", super::SortDirection::Asc))
            .unwrap()
            .execute(&index, &pol, &Profile::INITIAL)
            .unwrap();
        assert!(empty_page.rows.is_empty());
        assert!(empty_page.complete);
        assert!(empty_page.next_cursor.is_none());

        drop(index);
        let _ = std::fs::remove_file(path);
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig {
            cases: 24,
            failure_persistence: None,
            ..proptest::prelude::ProptestConfig::default()
        })]

        /// M8 (#27690) property test: sorted pagination across arbitrary graphs,
        /// page sizes, and directions equals brute-force reference sorting with
        /// zero duplicates or omissions.
        ///
        /// Oracle: in-memory reference nested-loop join sorted by `(dir(val), subj)`.
        #[test]
        fn prop_sorted_join_pagination_matches_reference(
            items in proptest::collection::vec((0u8..8, 0u8..5), 1..16),
            page_limit in 1u32..6,
            desc in proptest::bool::ANY,
        ) {
            let g1 = [42u8; 32];
            let path = tmp_path("prop-sort");
            let index = GraphIndex::open(&path).unwrap();
            let mut triples = Vec::with_capacity(items.len());
            let mut expected = Vec::with_capacity(items.len());
            for (i, (s_id, v_id)) in items.iter().enumerate() {
                let s_str = format!("s{s_id}");
                let v_str = format!("v{v_id}");
                let mut rec = [0u8; 32];
                rec[0..4].copy_from_slice(&(i as u32 + 1).to_be_bytes());
                triples.push(IndexedTriple {
                    key: AssertionKey { record: rec, index: 0 },
                    graph: g1,
                    subject: term(&s_str).to_bytes().unwrap(),
                    predicate: term("p").to_bytes().unwrap(),
                    object: term(&v_str).to_bytes().unwrap(),
                });
                expected.push((term(&v_str).to_bytes().unwrap(), term(&s_str).to_bytes().unwrap(), rec, s_str, v_str));
            }
            index.rebuild(triples).unwrap();
            let dir = if desc { super::SortDirection::Desc } else { super::SortDirection::Asc };
            expected.sort_by(|a, b| {
                let p = if desc { b.0.cmp(&a.0) } else { a.0.cmp(&b.0) };
                p.then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2))
            });
            let oracle: Vec<(Term, Term)> = expected.into_iter().map(|(_, _, _, s, v)| (term(&s), term(&v))).collect();

            let s = Variable::new("s").unwrap();
            let v = Variable::new("v").unwrap();
            let q = CoreQuery {
                patterns: vec![TriplePattern {
                    graph: Some(LogicalGraphId::new(g1)),
                    subject: Some(TermPattern::Var(s.clone())),
                    predicate: Some(TermPattern::Exact(term("p"))),
                    object: Some(TermPattern::Var(v.clone())),
                }],
                projection: vec![s, v],
                limit: Some(page_limit),
                cursor: None,
            };
            let pol = Pol(BTreeSet::from([g1]), 1, DisclosureProfile::LowDisclosure);
            let spec = super::JoinSortSpec::new("v", dir);

            let mut got = Vec::new();
            let mut cur = None;
            loop {
                let mut qp = q.clone();
                qp.cursor = cur;
                let page = GraphJoinIR::new(qp)
                    .unwrap()
                    .with_sort(spec.clone())
                    .unwrap()
                    .execute(&index, &pol, &Profile::INITIAL)
                    .unwrap();
                got.extend(page.rows.into_iter().map(|r| (r.values[0].clone(), r.values[1].clone())));
                match page.next_cursor {
                    Some(c) => cur = Some(c),
                    None => break,
                }
            }
            drop(index);
            let _ = std::fs::remove_file(path);
            proptest::prop_assert_eq!(got, oracle);
        }
    }
}
