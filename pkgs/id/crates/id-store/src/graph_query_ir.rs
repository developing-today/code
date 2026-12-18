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
    TriplePatternSource, Variable, canonical_term_bytes, fold_frontiers, hash_profile_from_tag,
    scope_hash as core_scope_hash,
};
use id_core::graph::term::{Term as CoreTerm, Triple as CoreTriple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};

use crate::graph_index::{
    AssertionKey, AuthorSeqEntry, Continuation, GraphIndex, GraphReadSession, IndexError,
    IndexedTriple, Order, Pattern, ROW_CEILING, ScanCost, TypeTimeEntry, Willow3dEntry, plan,
    row_key,
};

const QUERY_DOMAIN: &str = "id graph query ir v1";
const SNAPSHOT_DOMAIN: &str = "id graph index snapshot v1";
const GRAPH_FRONTIER_DOMAIN: &str = "id graph index graph frontier v1";
const SCOPE_DOMAIN: &str = "id graph query scope v1";
const CORE_JOIN_QUERY_DOMAIN: &str = "id graph core join query ir v1";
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

// ---------------------------------------------------------------------------
// Multi-pattern conjunctive GraphJoinIR (O(page) tight-prefix DFS)
// ---------------------------------------------------------------------------

/// Term position inside a [`GraphJoinPattern`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum JoinTermPattern {
    /// Exact canonical term bytes.
    Exact(Vec<u8>),
    /// Named variable bound across conjunction patterns.
    Var(String),
}

/// One triple pattern inside a [`GraphJoinIR`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GraphJoinPattern {
    /// Optional fixed logical graph (`None` scans all readable graphs).
    pub graph: Option<[u8; 32]>,
    /// Subject term pattern (`None` = wildcard).
    pub subject: Option<JoinTermPattern>,
    /// Predicate term pattern (`None` = wildcard).
    pub predicate: Option<JoinTermPattern>,
    /// Object term pattern (`None` = wildcard).
    pub object: Option<JoinTermPattern>,
}

/// Cursor format emitted by [`GraphJoinIR`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JoinCursorFormat {
    /// `id_core::graph::cursor::Cursor` format v3 (`AssertionRef` keyset).
    #[default]
    CoreKeysetV3,
    /// `id_core::graph::cursor::KeysetCursorV2` (`KC2` checksummed binary).
    KeysetV2,
}

/// One assertion matched by a pattern inside a [`GraphJoinRow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinMatchedAssertion {
    /// Logical graph of the matched assertion.
    pub graph: [u8; 32],
    /// Record and triple index identity.
    pub key: AssertionKey,
    /// Canonical subject bytes.
    pub subject: Vec<u8>,
    /// Canonical predicate bytes.
    pub predicate: Vec<u8>,
    /// Canonical object bytes.
    pub object: Vec<u8>,
}

impl JoinMatchedAssertion {
    fn from_indexed(t: IndexedTriple) -> Self {
        Self {
            graph: t.graph,
            key: t.key,
            subject: t.subject,
            predicate: t.predicate,
            object: t.object,
        }
    }

    fn assertion_ref(&self) -> AssertionRef {
        AssertionRef {
            graph: self.graph,
            tag: HashProfile::RawBlake3_256.tag(),
            digest: self.key.record,
            index: self.key.index,
        }
    }
}

/// One projected row produced by [`GraphJoinIR`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphJoinRow {
    /// Canonical term bytes for each variable in [`GraphJoinIR::projection`].
    pub values: Vec<Vec<u8>>,
    /// Matched assertion per pattern, in pattern order.
    pub matched: Vec<JoinMatchedAssertion>,
}

/// One bounded page produced by [`GraphJoinIR`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphJoinPage {
    /// Matching rows in deterministic tight-prefix key order.
    pub rows: Vec<GraphJoinRow>,
    /// Opaque continuation cursor (`CoreKeysetV3` or `KeysetV2`), present iff more rows follow.
    pub next_cursor: Option<Vec<u8>>,
    /// Capability-scoped frontier anchor across readable graphs.
    pub snapshot_anchor: [u8; 32],
    /// `true` iff no further rows follow.
    pub complete: bool,
    /// Accumulated index scan steps and bytes.
    pub cost: ScanCost,
}

/// Multi-pattern conjunctive query lowered onto `GraphIndex` `SPO`/`POS`/`OSP` scans
/// with `O(page)` tight-prefix DFS keyset seeking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphJoinIR {
    patterns: Vec<GraphJoinPattern>,
    projection: Vec<String>,
    core_digest_override: Option<[u8; 32]>,
}

impl GraphJoinIR {
    /// Builds and validates a conjunctive join IR (`1..=MAX_PATTERNS` patterns, all projected
    /// variables bound by at least one pattern).
    ///
    /// # Errors
    ///
    /// [`QueryError::InvalidPattern`] on empty/oversized pattern lists or unbound projected variables.
    pub fn new(patterns: Vec<GraphJoinPattern>, projection: Vec<String>) -> Result<Self, QueryError> {
        if patterns.is_empty() {
            return Err(QueryError::InvalidPattern("a query needs a pattern"));
        }
        if patterns.len() > MAX_PATTERNS {
            return Err(QueryError::InvalidPattern("too many patterns"));
        }
        let mut bound = BTreeSet::new();
        for p in &patterns {
            for pos in [&p.subject, &p.predicate, &p.object] {
                if let Some(JoinTermPattern::Var(name)) = pos {
                    bound.insert(name.as_str());
                }
            }
        }
        if !projection.iter().all(|v| bound.contains(v.as_str())) {
            return Err(QueryError::InvalidPattern(
                "projected variable is not in any pattern",
            ));
        }
        Ok(Self {
            patterns,
            projection,
            core_digest_override: None,
        })
    }

    /// Lowers a validated [`id_core::graph::query::Query`] into [`GraphJoinIR`].
    ///
    /// # Errors
    ///
    /// [`QueryError::InvalidPattern`] if query structure or term encoding fails.
    pub fn try_from_core_query(query: &CoreQuery) -> Result<Self, QueryError> {
        let conv_pos = |pos: Option<&CoreTermPattern>| -> Result<Option<JoinTermPattern>, QueryError> {
            match pos {
                None => Ok(None),
                Some(CoreTermPattern::Exact(term)) => {
                    Ok(Some(JoinTermPattern::Exact(canonical_term_bytes(term)?)))
                }
                Some(CoreTermPattern::Var(var)) => {
                    Ok(Some(JoinTermPattern::Var(var.name().to_owned())))
                }
            }
        };
        let mut patterns = Vec::with_capacity(query.patterns.len());
        for p in &query.patterns {
            patterns.push(GraphJoinPattern {
                graph: p.graph.map(|g| *g.as_bytes()),
                subject: conv_pos(p.subject.as_ref())?,
                predicate: conv_pos(p.predicate.as_ref())?,
                object: conv_pos(p.object.as_ref())?,
            });
        }
        let projection = query
            .projection
            .iter()
            .map(|v| v.name().to_owned())
            .collect();
        let mut ir = Self::new(patterns, projection)?;
        ir.core_digest_override = Some(query.digest());
        Ok(ir)
    }

    /// Returns the patterns.
    #[must_use]
    pub fn patterns(&self) -> &[GraphJoinPattern] {
        &self.patterns
    }

    /// Returns the projected variable names.
    #[must_use]
    pub fn projection(&self) -> &[String] {
        &self.projection
    }

    /// Executes one bounded page of this conjunctive join against `index`, emitting
    /// `CoreKeysetV3` cursors by default and supporting resume from either `CoreKeysetV3`
    /// or `KeysetCursorV2`.
    ///
    /// # Errors
    ///
    /// Returns [`QueryError`] on invalid limits, unauthorized named graphs under
    /// [`DisclosureProfile::DiscloseUnauthorized`], mismatched/expired cursors, budget exceedance,
    /// or index corruption/failure.
    pub fn execute(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<GraphJoinPage, QueryError> {
        self.execute_with_profile(
            index,
            policy,
            after,
            limit,
            u64::MAX,
            JoinCursorFormat::CoreKeysetV3,
        )
    }

    /// Executes one bounded page with explicit `max_steps` budget and cursor emission format.
    ///
    /// # Errors
    ///
    /// See [`Self::execute`].
    pub fn execute_with_profile(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
        max_steps: u64,
        cursor_format: JoinCursorFormat,
    ) -> Result<GraphJoinPage, QueryError> {
        if limit == 0 || limit > ROW_CEILING {
            return Err(IndexError::LimitOutOfRange(limit).into());
        }
        if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized
            && self
                .patterns
                .iter()
                .filter_map(|p| p.graph)
                .any(|g| !policy.may_read(&LogicalGraphId::new(g)))
        {
            return Err(QueryError::UnauthorizedGraph);
        }

        let session = index.open_read_session()?;
        let readable = session.readable_graphs(policy)?;
        let frontier = readable_core_frontier(&session, &readable)?;
        let anchor = readable_snapshot_anchor(&session, &readable)?;
        let scope = core_scope_hash(&readable);
        let policy_epoch = policy.authority_generation();
        let core_digest = self
            .core_digest_override
            .unwrap_or_else(|| self.core_style_digest());
        let v2_digest = self.v2_digest();

        let resume_bounds: Option<Vec<([u8; 32], Vec<u8>)>> = match after {
            Some(bytes) => {
                let refs = if bytes.starts_with(b"KC2") {
                    let cursor =
                        check_keyset_v2_cursor(bytes, &v2_digest, &anchor, policy_epoch, &scope)?;
                    decode_keyset_v2_refs(&cursor.last_key)?
                } else {
                    Cursor::from_bytes(bytes.to_vec())
                        .resume_keyset(frontier, core_digest, policy_epoch, scope)?
                };
                if refs.len() != self.patterns.len() {
                    return Err(QueryError::CursorMismatch);
                }
                let mut bounds = Vec::with_capacity(refs.len());
                let mut check_bindings = BTreeMap::new();
                for (idx, aref) in refs.iter().enumerate() {
                    if hash_profile_from_tag(aref.tag).is_none()
                        || readable.binary_search(&aref.graph).is_err()
                    {
                        return Err(QueryError::CursorMismatch);
                    }
                    let Some(triple) = session.lookup_assertion(
                        &aref.graph,
                        AssertionKey {
                            record: aref.digest,
                            index: aref.index,
                        },
                    )?
                    else {
                        return Err(QueryError::CursorMismatch);
                    };
                    let idx_pat = pattern_for(&self.patterns[idx], triple.graph, &check_bindings);
                    let (order, _) = plan(&idx_pat);
                    if !bind_join_pattern(&self.patterns[idx], &triple, &mut check_bindings) {
                        return Err(QueryError::CursorMismatch);
                    }
                    let exact_key = row_key(&triple, order);
                    bounds.push((triple.graph, exact_key));
                }
                Some(bounds)
            }
            None => None,
        };

        let mut collected: Vec<GraphJoinRow> = Vec::with_capacity((limit + 1).min(128));
        let mut chosen: Vec<JoinMatchedAssertion> = Vec::with_capacity(self.patterns.len());
        let mut cost = ScanCost::default();
        let initial_bindings = BTreeMap::new();

        let _ = dfs_join(
            &session,
            &self.patterns,
            &self.projection,
            &readable,
            policy,
            resume_bounds.as_deref(),
            0,
            resume_bounds.is_some(),
            &initial_bindings,
            &mut chosen,
            &mut collected,
            limit,
            max_steps,
            &mut cost,
        )?;

        let more = collected.len() > limit;
        if more {
            collected.truncate(limit);
        }
        let next_cursor = if more {
            collected.last().map(|last_row| {
                let refs: Vec<AssertionRef> = last_row
                    .matched
                    .iter()
                    .map(JoinMatchedAssertion::assertion_ref)
                    .collect();
                match cursor_format {
                    JoinCursorFormat::CoreKeysetV3 => {
                        Cursor::keyset(frontier, core_digest, policy_epoch, scope, &refs)
                            .as_bytes()
                            .to_vec()
                    }
                    JoinCursorFormat::KeysetV2 => KeysetCursorV2 {
                        query_digest: v2_digest,
                        snapshot_anchor: anchor,
                        policy_epoch,
                        cap_scope_hash: scope,
                        last_key: encode_keyset_v2_refs(&refs),
                    }
                    .encode(),
                }
            })
        } else {
            None
        };

        Ok(GraphJoinPage {
            rows: collected,
            next_cursor,
            snapshot_anchor: anchor,
            complete: !more,
            cost,
        })
    }

    fn core_style_digest(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new_derive_key(CORE_JOIN_QUERY_DOMAIN);
        hasher.update(&(self.patterns.len() as u64).to_be_bytes());
        for p in &self.patterns {
            match p.graph {
                Some(g) => {
                    hasher.update(&[1]);
                    hasher.update(&g);
                }
                None => {
                    hasher.update(&[0]);
                }
            }
            for pos in [&p.subject, &p.predicate, &p.object] {
                hash_join_term(&mut hasher, pos.as_ref());
            }
        }
        hasher.update(&(self.projection.len() as u64).to_be_bytes());
        for v in &self.projection {
            hasher.update(&(v.len() as u64).to_be_bytes());
            hasher.update(v.as_bytes());
        }
        *hasher.finalize().as_bytes()
    }

    fn v2_digest(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new_derive_key(QUERY_DOMAIN);
        hasher.update(&self.core_style_digest());
        *hasher.finalize().as_bytes()
    }
}

fn hash_join_term(hasher: &mut blake3::Hasher, pos: Option<&JoinTermPattern>) {
    match pos {
        None => {
            hasher.update(&[0]);
        }
        Some(JoinTermPattern::Exact(bytes)) => {
            hasher.update(&[1]);
            hasher.update(&(bytes.len() as u64).to_be_bytes());
            hasher.update(bytes);
        }
        Some(JoinTermPattern::Var(name)) => {
            hasher.update(&[2]);
            hasher.update(&(name.len() as u64).to_be_bytes());
            hasher.update(name.as_bytes());
        }
    }
}

fn encode_keyset_v2_refs(refs: &[AssertionRef]) -> Vec<u8> {
    let mut enc = TupleEncoder::new();
    for r in refs {
        enc.bytes(&r.graph)
            .int(i64::from(r.tag))
            .bytes(&r.digest)
            .int(i64::from(r.index));
    }
    enc.build()
}

fn decode_keyset_v2_refs(bytes: &[u8]) -> Result<Vec<AssertionRef>, QueryError> {
    let vals = decode_tuple(bytes).map_err(|_| QueryError::CursorMismatch)?;
    if vals.is_empty() || vals.len() % 4 != 0 {
        return Err(QueryError::CursorMismatch);
    }
    let mut out = Vec::with_capacity(vals.len() / 4);
    for chunk in vals.chunks_exact(4) {
        let [
            TupleValue::Bytes(g),
            TupleValue::Int(tag),
            TupleValue::Bytes(digest),
            TupleValue::Int(idx),
        ] = chunk
        else {
            return Err(QueryError::CursorMismatch);
        };
        out.push(AssertionRef {
            graph: g.as_slice().try_into().map_err(|_| QueryError::CursorMismatch)?,
            tag: u8::try_from(*tag).map_err(|_| QueryError::CursorMismatch)?,
            digest: digest
                .as_slice()
                .try_into()
                .map_err(|_| QueryError::CursorMismatch)?,
            index: u32::try_from(*idx).map_err(|_| QueryError::CursorMismatch)?,
        });
    }
    Ok(out)
}

fn resolve_join_term(
    pos: Option<&JoinTermPattern>,
    bindings: &BTreeMap<String, Vec<u8>>,
) -> Option<Vec<u8>> {
    match pos {
        None => None,
        Some(JoinTermPattern::Exact(bytes)) => Some(bytes.clone()),
        Some(JoinTermPattern::Var(name)) => bindings.get(name).cloned(),
    }
}

fn pattern_for(
    jp: &GraphJoinPattern,
    graph: [u8; 32],
    bindings: &BTreeMap<String, Vec<u8>>,
) -> Pattern {
    Pattern {
        graph,
        subject: resolve_join_term(jp.subject.as_ref(), bindings),
        predicate: resolve_join_term(jp.predicate.as_ref(), bindings),
        object: resolve_join_term(jp.object.as_ref(), bindings),
    }
}

fn bind_join_pos(
    pos: Option<&JoinTermPattern>,
    val: &[u8],
    bindings: &mut BTreeMap<String, Vec<u8>>,
) -> bool {
    match pos {
        None => true,
        Some(JoinTermPattern::Exact(expected)) => expected.as_slice() == val,
        Some(JoinTermPattern::Var(name)) => match bindings.get(name) {
            Some(existing) => existing.as_slice() == val,
            None => {
                bindings.insert(name.clone(), val.to_vec());
                true
            }
        },
    }
}

fn bind_join_pattern(
    jp: &GraphJoinPattern,
    triple: &IndexedTriple,
    bindings: &mut BTreeMap<String, Vec<u8>>,
) -> bool {
    jp.graph.is_none_or(|g| g == triple.graph)
        && bind_join_pos(jp.subject.as_ref(), &triple.subject, bindings)
        && bind_join_pos(jp.predicate.as_ref(), &triple.predicate, bindings)
        && bind_join_pos(jp.object.as_ref(), &triple.object, bindings)
}

#[allow(clippy::too_many_arguments)]
fn dfs_join(
    session: &GraphReadSession<'_>,
    patterns: &[GraphJoinPattern],
    projection: &[String],
    readable: &[[u8; 32]],
    policy: &dyn GraphReadPolicy,
    resume_bounds: Option<&[([u8; 32], Vec<u8>)]>,
    depth: usize,
    tight: bool,
    bindings: &BTreeMap<String, Vec<u8>>,
    chosen: &mut Vec<JoinMatchedAssertion>,
    out: &mut Vec<GraphJoinRow>,
    limit: usize,
    max_steps: u64,
    cost: &mut ScanCost,
) -> Result<bool, QueryError> {
    if depth == patterns.len() {
        let values = projection
            .iter()
            .map(|name| bindings[name].clone())
            .collect();
        out.push(GraphJoinRow {
            values,
            matched: chosen.clone(),
        });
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
    let start_idx = match bound {
        Some((bg, _)) => graphs.binary_search(bg).unwrap_or_else(|i| i),
        None => 0,
    };
    let is_last = depth + 1 == patterns.len();

    for &graph in &graphs[start_idx..] {
        let idx_pat = pattern_for(pattern, graph, bindings);
        let (order, prefix) = plan(&idx_pat);
        let is_bound_graph = bound.is_some_and(|(bg, _)| *bg == graph);
        let bound_key = if is_bound_graph {
            bound.map(|(_, k)| k.as_slice())
        } else {
            None
        };
        let mut next_start: Option<Vec<u8>> = None;
        let mut first_chunk = true;

        loop {
            let lower = if let Some(ref last_k) = next_start {
                Bound::Excluded(last_k.as_slice())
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

            let remaining_budget = max_steps.saturating_sub(cost.scanned_rows);
            let chunk_limit = if is_last {
                (limit + 1)
                    .saturating_sub(out.len())
                    .min(usize::try_from(remaining_budget.saturating_add(1)).unwrap_or(256))
                    .clamp(1, 256)
            } else {
                usize::try_from(remaining_budget.saturating_add(1).clamp(1, 256)).unwrap_or(256)
            };

            let (pairs, more, _) = session.seek_after(order, &prefix, lower, chunk_limit)?;
            let last_key = pairs.last().map(|(k, _)| k.clone());

            for (raw_key, triple) in pairs {
                cost.scanned_rows += 1;
                cost.scanned_bytes += raw_key.len() as u64;
                if cost.scanned_rows > max_steps {
                    return Err(QueryError::BudgetExceeded {
                        scanned: cost.scanned_rows,
                    });
                }
                let mut next_bindings = bindings.clone();
                if bind_join_pattern(pattern, &triple, &mut next_bindings) {
                    let child_tight = is_bound_graph && bound_key == Some(raw_key.as_slice());
                    chosen.push(JoinMatchedAssertion::from_indexed(triple));
                    let reached = dfs_join(
                        session,
                        patterns,
                        projection,
                        readable,
                        policy,
                        resume_bounds,
                        depth + 1,
                        child_tight,
                        &next_bindings,
                        chosen,
                        out,
                        limit,
                        max_steps,
                        cost,
                    )?;
                    chosen.pop();
                    if reached {
                        return Ok(true);
                    }
                }
            }

            if !more {
                break;
            }
            cost.scanned_rows += 1;
            if cost.scanned_rows > max_steps {
                return Err(QueryError::BudgetExceeded {
                    scanned: cost.scanned_rows,
                });
            }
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
/// [`QueryError`] on invalid query/limit, unauthorized graph under `DiscloseUnauthorized`,
/// expired/mismatched cursor, step budget exceedance, or term decoding failure.
pub fn run_core_query(
    query: &CoreQuery,
    index: &GraphIndex,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
) -> Result<CoreQueryPage, QueryError> {
    let ir = GraphJoinIR::try_from_core_query(query)?;
    let limit = query.limit.unwrap_or(profile.page_default);
    if limit == 0 || limit > profile.row_ceiling {
        return Err(QueryError::InvalidPattern(
            "limit must be 1 to the profile's row ceiling",
        ));
    }
    let after = query.cursor.as_ref().map(|c| c.as_bytes().to_vec());
    let page = ir.execute_with_profile(
        index,
        policy,
        after.as_deref(),
        usize::try_from(limit).unwrap_or(ROW_CEILING),
        profile.max_steps,
        JoinCursorFormat::CoreKeysetV3,
    )?;

    let mut rows = Vec::with_capacity(page.rows.len());
    for row in page.rows {
        let mut values = Vec::with_capacity(row.values.len());
        for raw in row.values {
            values.push(CoreTerm::from_bytes(&raw).map_err(|_| QueryError::InvalidTermEncoding)?);
        }
        let matched = row
            .matched
            .into_iter()
            .map(|m| Matched {
                record: EnvelopeId::from_content_id(ContentId::new(
                    HashProfile::RawBlake3_256,
                    m.key.record,
                )),
                index: m.key.index,
                source_record: None,
            })
            .collect();
        rows.push(CoreRow { values, matched });
    }
    let session = index.open_read_session()?;
    let readable = session.readable_graphs(policy)?;
    let frontier = readable_core_frontier(&session, &readable)?;
    Ok(CoreQueryPage {
        complete: page.complete,
        cost: id_core::graph::query::Cost {
            scanned: page.cost.scanned_rows,
            returned: u32::try_from(rows.len()).unwrap_or(u32::MAX),
        },
        rows,
        next_cursor: page.next_cursor.map(Cursor::from_bytes),
        snapshot: frontier,
    })
}

// ---------------------------------------------------------------------------
// TriplePatternSource adapters + evaluate_datalog
// ---------------------------------------------------------------------------

fn indexed_to_stored(triple: &IndexedTriple) -> Result<StoredAssertion, CoreQueryError> {
    let subject = CoreTerm::from_bytes(&triple.subject)
        .map_err(|_| CoreQueryError::InvalidPattern("subject term is not canonical CBOR"))?;
    let predicate = CoreTerm::from_bytes(&triple.predicate)
        .map_err(|_| CoreQueryError::InvalidPattern("predicate term is not canonical CBOR"))?;
    let object = CoreTerm::from_bytes(&triple.object)
        .map_err(|_| CoreQueryError::InvalidPattern("object term is not canonical CBOR"))?;
    Ok(StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            triple.key.record,
        )),
        index: triple.key.index,
        graph: LogicalGraphId::new(triple.graph),
        triple: CoreTriple::new(subject, predicate, object),
        source_record: None,
    })
}

fn encode_source_seek(mode: u8, graph: [u8; 32], key: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 32 + key.len());
    out.push(mode);
    out.extend_from_slice(&graph);
    out.extend_from_slice(key);
    out
}

fn decode_source_seek(bytes: &[u8]) -> Result<(bool, [u8; 32], &[u8]), CoreQueryError> {
    if bytes.len() < 33 {
        return Err(CoreQueryError::CursorMismatch);
    }
    let inclusive = match bytes[0] {
        SOURCE_SEEK_EXCLUDED => false,
        SOURCE_SEEK_INCLUDED => true,
        _ => return Err(CoreQueryError::CursorMismatch),
    };
    let graph: [u8; 32] = bytes[1..33]
        .try_into()
        .map_err(|_| CoreQueryError::CursorMismatch)?;
    Ok((inclusive, graph, &bytes[33..]))
}

impl TriplePatternSource for GraphReadSession<'_> {
    fn readable_graphs(&self, policy: &dyn GraphReadPolicy) -> Result<Vec<[u8; 32]>, CoreQueryError> {
        self.readable_graphs(policy)
            .map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))
    }

    fn visible_frontier(&self, policy: &dyn GraphReadPolicy) -> Result<Frontier, CoreQueryError> {
        let readable = self.readable_graphs(policy)?;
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
        let single;
        let all_readable;
        let graphs: &[[u8; 32]] = match pattern.graph {
            Some(g) => {
                if !policy.may_read(&LogicalGraphId::new(g)) {
                    if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
                        return Err(CoreQueryError::UnauthorizedGraph);
                    }
                    return Ok(PatternScanPage {
                        rows: Vec::new(),
                        next_after: None,
                        scanned_steps: 0,
                    });
                }
                single = [g];
                &single[..]
            }
            None => {
                all_readable = self.readable_graphs(policy)?;
                &all_readable[..]
            }
        };

        let seek = after.map(decode_source_seek).transpose()?;
        let start_idx = match seek {
            Some((_, bg, _)) => graphs.binary_search(&bg).unwrap_or_else(|i| i),
            None => 0,
        };

        let mut rows = Vec::new();
        let mut scanned_steps = 0_u64;
        let mut last_pos: Option<([u8; 32], Vec<u8>)> = None;
        let mut has_more = false;

        for (offset, &graph) in graphs[start_idx..].iter().enumerate() {
            let idx_pat = Pattern {
                graph,
                subject: pattern.subject.map(<[u8]>::to_vec),
                predicate: pattern.predicate.map(<[u8]>::to_vec),
                object: pattern.object.map(<[u8]>::to_vec),
            };
            let (order, prefix) = plan(&idx_pat);
            let lower = if offset == 0
                && let Some((inclusive, bg, bk)) = seek
                && bg == graph
            {
                if inclusive {
                    Bound::Included(bk)
                } else {
                    Bound::Excluded(bk)
                }
            } else {
                Bound::Included(prefix.as_slice())
            };

            let need = limit.saturating_sub(rows.len());
            if need == 0 {
                let (exists, cost) = self
                    .prefix_exists(order, &prefix)
                    .map_err(|_| CoreQueryError::InvalidPattern("graph index scan failed"))?;
                scanned_steps = scanned_steps.saturating_add(cost.scanned_rows);
                if exists {
                    has_more = true;
                    break;
                }
                continue;
            }

            let (pairs, graph_more, cost) = self
                .seek_after(order, &prefix, lower, need)
                .map_err(|_| CoreQueryError::InvalidPattern("graph index scan failed"))?;
            scanned_steps = scanned_steps.saturating_add(cost.scanned_rows);
            for (raw_key, triple) in pairs {
                rows.push(indexed_to_stored(&triple)?);
                last_pos = Some((graph, raw_key));
            }
            if graph_more {
                has_more = true;
                break;
            }
        }

        let next_after = if has_more {
            last_pos.map(|(g, k)| encode_source_seek(SOURCE_SEEK_EXCLUDED, g, &k))
        } else {
            None
        };
        Ok(PatternScanPage {
            rows,
            next_after,
            scanned_steps,
        })
    }

    fn contains_pattern(
        &self,
        pattern: &ByteTriplePattern<'_>,
        policy: &dyn GraphReadPolicy,
    ) -> Result<(bool, u64), CoreQueryError> {
        let single;
        let all_readable;
        let graphs: &[[u8; 32]] = match pattern.graph {
            Some(g) => {
                if !policy.may_read(&LogicalGraphId::new(g)) {
                    if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
                        return Err(CoreQueryError::UnauthorizedGraph);
                    }
                    return Ok((false, 0));
                }
                single = [g];
                &single[..]
            }
            None => {
                all_readable = self.readable_graphs(policy)?;
                &all_readable[..]
            }
        };
        let mut scanned_steps = 0_u64;
        for &graph in graphs {
            let idx_pat = Pattern {
                graph,
                subject: pattern.subject.map(<[u8]>::to_vec),
                predicate: pattern.predicate.map(<[u8]>::to_vec),
                object: pattern.object.map(<[u8]>::to_vec),
            };
            let (order, prefix) = plan(&idx_pat);
            let (exists, cost) = self
                .prefix_exists(order, &prefix)
                .map_err(|_| CoreQueryError::InvalidPattern("graph index probe failed"))?;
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
        let found = self
            .lookup_assertion(
                &id.graph,
                AssertionKey {
                    record: id.digest,
                    index: id.index,
                },
            )
            .map_err(|_| CoreQueryError::InvalidPattern("graph index lookup failed"))?;
        found.as_ref().map(indexed_to_stored).transpose()
    }

    fn resume_token(
        &self,
        assertion: &StoredAssertion,
        pattern: &ByteTriplePattern<'_>,
        inclusive: bool,
    ) -> Result<Option<Vec<u8>>, CoreQueryError> {
        let s = canonical_term_bytes(&assertion.triple.subject)?;
        let p = canonical_term_bytes(&assertion.triple.predicate)?;
        let o = canonical_term_bytes(&assertion.triple.object)?;
        let triple = IndexedTriple {
            key: AssertionKey {
                record: *assertion.record.content_id().digest(),
                index: assertion.index,
            },
            graph: *assertion.graph.as_bytes(),
            subject: s,
            predicate: p,
            object: o,
        };
        let (order, _) = plan(&Pattern {
            graph: triple.graph,
            subject: pattern.subject.map(<[u8]>::to_vec),
            predicate: pattern.predicate.map(<[u8]>::to_vec),
            object: pattern.object.map(<[u8]>::to_vec),
        });
        let mode = if inclusive {
            SOURCE_SEEK_INCLUDED
        } else {
            SOURCE_SEEK_EXCLUDED
        };
        Ok(Some(encode_source_seek(
            mode,
            triple.graph,
            &row_key(&triple, order),
        )))
    }
}

impl TriplePatternSource for GraphIndex {
    fn readable_graphs(&self, policy: &dyn GraphReadPolicy) -> Result<Vec<[u8; 32]>, CoreQueryError> {
        let session = self
            .open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))?;
        session.readable_graphs(policy)
    }

    fn visible_frontier(&self, policy: &dyn GraphReadPolicy) -> Result<Frontier, CoreQueryError> {
        let session = self
            .open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))?;
        session.visible_frontier(policy)
    }

    fn scan_pattern(
        &self,
        pattern: &ByteTriplePattern<'_>,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<PatternScanPage, CoreQueryError> {
        let session = self
            .open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))?;
        session.scan_pattern(pattern, policy, after, limit)
    }

    fn contains_pattern(
        &self,
        pattern: &ByteTriplePattern<'_>,
        policy: &dyn GraphReadPolicy,
    ) -> Result<(bool, u64), CoreQueryError> {
        let session = self
            .open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))?;
        session.contains_pattern(pattern, policy)
    }

    fn lookup_assertion(
        &self,
        id: &AssertionRef,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Option<StoredAssertion>, CoreQueryError> {
        let session = self
            .open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))?;
        session.lookup_assertion(id, policy)
    }

    fn resume_token(
        &self,
        assertion: &StoredAssertion,
        pattern: &ByteTriplePattern<'_>,
        inclusive: bool,
    ) -> Result<Option<Vec<u8>>, CoreQueryError> {
        let session = self
            .open_read_session()
            .map_err(|_| CoreQueryError::InvalidPattern("graph index unavailable"))?;
        session.resume_token(assertion, pattern, inclusive)
    }
}

/// Evaluates a stratified Datalog [`Program`] directly against [`GraphIndex`] inside a single
/// [`GraphReadSession`], lowering literals onto `SPO`/`POS`/`OSP` prefix scans and existence probes.
///
/// # Errors
///
/// [`DatalogError`] on invalid/unstratified programs, blown limits, or an unavailable index.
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
