//! Bounded read-only triple-pattern queries (slice A-GRAPH-9126-01,
//! #10221; design part A §5.1, statements S5.8, S5.10, S5.11).
//!
//! A [`Query`] is a non-empty conjunction of [`TriplePattern`]s over a
//! fixed [`Snapshot`] of assertions. Each pattern position is a wildcard,
//! an exact [`Term`] or a [`Variable`]; a variable bound in one place
//! must bind the same term everywhere it occurs. There are no updates,
//! property paths, federation, entailment or caller-chosen sort.
//!
//! Rows come out in one stable total order: for each pattern in turn,
//! `(graph, subject, predicate, object, assertion id)`, with terms
//! compared by their canonical bytes. Every row carries the assertions it
//! matched and their `source_record` provenance.
//!
//! Every query runs under a read policy and an operator [`Profile`]:
//!
//! - under the default [`DisclosureProfile::DiscloseUnauthorized`], a
//!   pattern that names a graph the policy does not allow fails with
//!   [`QueryError::UnauthorizedGraph`]; under
//!   [`DisclosureProfile::LowDisclosure`], an unauthorized named graph is
//!   treated identically to an empty or nonexistent graph; assertions in
//!   unreadable graphs are never visited, so they cannot change a result,
//!   a frontier, a cursor or a cost;
//! - every page is limited, and a request cannot raise the profile's row
//!   ceiling;
//! - evaluation counts index steps, and running past the profile's step
//!   budget fails with [`QueryError::BudgetExceeded`] instead of
//!   returning rows that look complete.
//!
//! Each pattern reads its candidates from the snapshot's indexes. For
//! every partial row, the subject, object and predicate positions whose
//! term is already known (exact, or a variable an earlier pattern bound)
//! each name a candidate list: the assertions with that term in that
//! position, in the readable graphs. The shortest list is read; with no
//! known term, every assertion in the readable graphs is. Every
//! candidate read is one step, so a point lookup costs its answer, not
//! the snapshot's size, and a query's cost is the same whatever sits in
//! graphs the caller cannot read. The last pattern stops as soon as it
//! holds every row through the end of the page plus one more, which is
//! all a page needs to know whether more rows follow, so a first page
//! over a hot node costs about its page size, not the node's degree.
//!
//! A page that is not the last carries a keyset [`Cursor`] (format v3,
//! #21519) bound to the snapshot frontier, the query, the authority
//! generation, the capability scope (the readable graph set) and the
//! assertions the page's last row matched (see [`super::cursor`]). A
//! resumed page seeks just past that row: each pattern skips, without
//! counting a step, the candidates that would only rebuild rows at or
//! before it, so a later page over a hot node costs about its page size
//! too, not the rows already returned. Format-v2 offset cursors are
//! refused.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use super::cursor::{
    AssertionRef, Cursor, CursorError, Frontier, KEYSET_CURSOR_VERSION, MAX_KEYSET_ENTRIES,
};
use super::term::{Term, Triple};
use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::id_shape::HashProfile;
use crate::signed_envelope::{EnvelopeId, LogicalGraphId};

/// Most patterns one query may join.
pub const MAX_PATTERNS: usize = 8;
/// Longest variable name, in bytes.
pub const MAX_VARIABLE_BYTES: usize = 64;

const FRONTIER_DOMAIN: &[u8] = b"id/graph-frontier/v1\0";
const GRAPH_FRONTIER_DOMAIN: &[u8] = b"id/graph-logical-frontier/v1\0";
const QUERY_DOMAIN: &[u8] = b"id/graph-query/v1\0";
const SCOPE_DOMAIN: &[u8] = b"id/graph-query-cap-scope/v1\0";

/// Operator-validated finite ceilings. Requests cannot raise them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    /// Rows per page when a query names no limit.
    pub page_default: u32,
    /// Largest limit a query may ask for.
    pub row_ceiling: u32,
    /// Most index steps one page evaluation may take.
    pub max_steps: u64,
}

impl Profile {
    /// The design's initial deployment profile.
    pub const INITIAL: Self = Self {
        page_default: 100,
        row_ceiling: 1_000,
        max_steps: 1_000_000,
    };
}

/// Controls how [`run`] responds when a pattern explicitly names a
/// logical graph that [`GraphReadPolicy::may_read`] denies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DisclosureProfile {
    /// Refuse patterns naming an unauthorized graph with
    /// [`QueryError::UnauthorizedGraph`].
    #[default]
    DiscloseUnauthorized,
    /// Treat an unauthorized named graph identically to an empty or
    /// nonexistent readable graph: zero candidates, zero scanned steps,
    /// and no [`QueryError::UnauthorizedGraph`] error.
    LowDisclosure,
}

/// Decides which logical graphs the caller may read.
pub trait GraphReadPolicy {
    /// Whether the caller may read `graph`.
    fn may_read(&self, graph: &LogicalGraphId) -> bool;

    /// The authority generation this policy speaks for (#18874).
    ///
    /// Cursors bind the generation they were issued under; a resume
    /// whose policy reports a different generation is refused, so a
    /// revocation learned between pages cannot be silently outlived by
    /// a cached cursor. An implementation whose authority can change
    /// (group membership, grant revocation, ceiling change) MUST
    /// advance its generation whenever that authority changes, exactly
    /// as feed projections advance theirs. The default `0` is for
    /// policies whose authority never changes.
    fn authority_generation(&self) -> u64 {
        0
    }

    /// How [`run`] handles patterns naming an unauthorized graph.
    ///
    /// Defaults to [`DisclosureProfile::DiscloseUnauthorized`] for
    /// backward compatibility; callers requiring low-disclosure
    /// non-interference override this to return
    /// [`DisclosureProfile::LowDisclosure`].
    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::DiscloseUnauthorized
    }
}

/// A query variable name: 1 to 64 ASCII letters, digits or `_`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Variable(String);

impl Variable {
    /// A variable from its name.
    ///
    /// # Errors
    ///
    /// [`QueryError::InvalidPattern`] for an empty, overlong or
    /// non-identifier name.
    pub fn new(name: &str) -> Result<Self, QueryError> {
        if name.is_empty()
            || name.len() > MAX_VARIABLE_BYTES
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(QueryError::InvalidPattern("bad variable name"));
        }
        Ok(Self(name.to_owned()))
    }

    /// The name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0
    }
}

/// One position of a triple pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermPattern {
    /// Matches exactly this term.
    Exact(Term),
    /// Binds, or must equal, this variable.
    Var(Variable),
}

/// A pattern over one assertion. `None` positions match anything.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TriplePattern {
    /// Restricts the match to one logical graph.
    pub graph: Option<LogicalGraphId>,
    /// Subject position.
    pub subject: Option<TermPattern>,
    /// Predicate position.
    pub predicate: Option<TermPattern>,
    /// Object position.
    pub object: Option<TermPattern>,
}

/// A conjunctive query and its page request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// The patterns, joined on shared variables.
    pub patterns: Vec<TriplePattern>,
    /// The variables each row reports, in this order.
    pub projection: Vec<Variable>,
    /// Rows per page; `None` takes the profile's default.
    pub limit: Option<u32>,
    /// Where the previous page stopped.
    pub cursor: Option<Cursor>,
}

/// One verified assertion in a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAssertion {
    /// The signed record the triple came from.
    pub record: EnvelopeId,
    /// Its position in that record.
    pub index: u32,
    /// Its logical graph.
    pub graph: LogicalGraphId,
    /// The triple.
    pub triple: Triple,
    /// The evidence the record names, if any.
    pub source_record: Option<EnvelopeId>,
}

/// An assertion's place in the stable order: graph, the three terms'
/// canonical bytes, then the assertion id (record, index).
type AssertionKey = ([u8; 32], [Vec<u8>; 3], (u8, [u8; 32], u32));

fn assertion_key(assertion: &StoredAssertion) -> AssertionKey {
    let id = assertion.record.content_id();
    let term = |t: &Term| t.to_bytes().unwrap_or_default();
    (
        *assertion.graph.as_bytes(),
        [
            term(&assertion.triple.subject),
            term(&assertion.triple.predicate),
            term(&assertion.triple.object),
        ],
        (id.profile().tag(), *id.digest(), assertion.index),
    )
}

/// The cursor identity of the assertion with `key`.
const fn assertion_ref(key: &AssertionKey) -> AssertionRef {
    let (graph, _, (tag, digest, index)) = key;
    AssertionRef {
        graph: *graph,
        tag: *tag,
        digest: *digest,
        index: *index,
    }
}

/// Disambiguated keyset cursor format version used only when a page boundary's
/// `(graph, record, index)` is shared by multiple distinct assertions.
pub const KEYSET_DISAMBIG_CURSOR_VERSION: u64 = 4;

const ASSERTION_TRIPLE_DOMAIN: &str = "id graph assertion triple v1";

/// Content digest over canonical `(subject, predicate, object)` bytes used to
/// disambiguate distinct triples that share `(graph, record, index)`.
#[must_use]
pub fn assertion_triple_digest(triple: &Triple) -> [u8; 32] {
    let mut h = blake3::Hasher::new_derive_key(ASSERTION_TRIPLE_DOMAIN);
    for t in [&triple.subject, &triple.predicate, &triple.object] {
        let bytes = t.to_bytes().unwrap_or_default();
        h.update(&(bytes.len() as u64).to_be_bytes());
        h.update(&bytes);
    }
    *h.finalize().as_bytes()
}

/// Content digest over raw canonical `(subject, predicate, object)` byte slices,
/// matching [`assertion_triple_digest`].
#[must_use]
pub fn raw_triple_digest(subject: &[u8], predicate: &[u8], object: &[u8]) -> [u8; 32] {
    let mut h = blake3::Hasher::new_derive_key(ASSERTION_TRIPLE_DOMAIN);
    for bytes in [subject, predicate, object] {
        h.update(&(bytes.len() as u64).to_be_bytes());
        h.update(bytes);
    }
    *h.finalize().as_bytes()
}

/// Encodes a format-v4 disambiguated keyset cursor carrying both [`AssertionRef`]s
/// and per-position triple digests for colliding `(graph, record, index)` boundaries.
#[must_use]
pub fn encode_keyset_disambig_cursor(
    frontier: Frontier,
    query: [u8; 32],
    generation: u64,
    scope: [u8; 32],
    last: &[AssertionRef],
    triple_digests: &[[u8; 32]],
) -> Cursor {
    let refs = last
        .iter()
        .map(|aref| {
            Value::Array(vec![
                Value::Bytes(aref.graph.to_vec()),
                Value::UInt(u64::from(aref.tag)),
                Value::Bytes(aref.digest.to_vec()),
                Value::UInt(u64::from(aref.index)),
            ])
        })
        .collect();
    let digests = triple_digests
        .iter()
        .map(|d| Value::Bytes(d.to_vec()))
        .collect();
    let value = Value::Array(vec![
        Value::UInt(KEYSET_DISAMBIG_CURSOR_VERSION),
        Value::Bytes(frontier.0.to_vec()),
        Value::Bytes(query.to_vec()),
        Value::UInt(generation),
        Value::Bytes(scope.to_vec()),
        Value::Array(refs),
        Value::Array(digests),
    ]);
    Cursor::from_bytes(encode_canonical(&value).unwrap_or_default())
}

/// Resumes either a standard v3 [`Cursor::keyset`] or a format-v4 disambiguated
/// keyset cursor (checking query, frontier, generation, and scope in the same order).
///
/// # Errors
///
/// [`CursorError::Mismatch`] on malformed/wrong-query cursors or
/// [`CursorError::Expired`] on stale frontier, generation, or scope.
#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
#[allow(clippy::type_complexity)] // single-site return pair, documented above - see #30153
pub fn resume_keyset_maybe_disambig(
    cursor: &Cursor,
    frontier: Frontier,
    query: [u8; 32],
    generation: u64,
    scope: [u8; 32],
) -> Result<(Vec<AssertionRef>, Option<Vec<[u8; 32]>>), CursorError> {
    if let Ok(Value::Array(items)) = decode_canonical(cursor.as_bytes())
        && let Some(Value::UInt(ver)) = items.first()
        && *ver == KEYSET_DISAMBIG_CURSOR_VERSION
    {
        let [
            Value::UInt(KEYSET_DISAMBIG_CURSOR_VERSION),
            Value::Bytes(at),
            Value::Bytes(for_query),
            Value::UInt(issued_under),
            Value::Bytes(for_scope),
            Value::Array(last),
            Value::Array(disambig),
        ] = items.as_slice()
        else {
            return Err(CursorError::Mismatch);
        };
        if last.is_empty() || last.len() > MAX_KEYSET_ENTRIES || disambig.len() != last.len() {
            return Err(CursorError::Mismatch);
        }
        let mut refs = Vec::with_capacity(last.len());
        for item in last {
            let Value::Array(fields) = item else {
                return Err(CursorError::Mismatch);
            };
            let [
                Value::Bytes(g),
                Value::UInt(tag),
                Value::Bytes(d),
                Value::UInt(i),
            ] = fields.as_slice()
            else {
                return Err(CursorError::Mismatch);
            };
            refs.push(AssertionRef {
                graph: g.as_slice().try_into().map_err(|_| CursorError::Mismatch)?,
                tag: u8::try_from(*tag).map_err(|_| CursorError::Mismatch)?,
                digest: d.as_slice().try_into().map_err(|_| CursorError::Mismatch)?,
                index: u32::try_from(*i).map_err(|_| CursorError::Mismatch)?,
            });
        }
        let mut digests = Vec::with_capacity(disambig.len());
        for item in disambig {
            let Value::Bytes(b) = item else {
                return Err(CursorError::Mismatch);
            };
            digests.push(b.as_slice().try_into().map_err(|_| CursorError::Mismatch)?);
        }
        if for_query.as_slice() != query.as_slice() {
            return Err(CursorError::Mismatch);
        }
        if at.as_slice() != frontier.0.as_slice() || *issued_under != generation {
            return Err(CursorError::Expired);
        }
        if for_scope.as_slice() != scope.as_slice() {
            return Err(CursorError::Expired);
        }
        return Ok((refs, Some(digests)));
    }
    let _ = KEYSET_CURSOR_VERSION;
    cursor
        .resume_keyset(frontier, query, generation, scope)
        .map(|refs| (refs, None))
}

/// Resolves a binary content-ID profile tag back to an admitted [`HashProfile`].
#[must_use]
pub fn hash_profile_from_tag(tag: u8) -> Option<HashProfile> {
    HashProfile::ALL
        .into_iter()
        .find(|profile| profile.tag() == tag)
}

/// Encodes `term` to canonical CBOR bytes, rejecting terms that exceed [`super::term::MAX_TERM_BYTES`].
///
/// # Errors
///
/// [`QueryError::InvalidPattern`] if encoding fails.
#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
pub fn canonical_term_bytes(term: &Term) -> Result<Vec<u8>, QueryError> {
    term.to_bytes()
        .map_err(|_| QueryError::InvalidPattern("term exceeds maximum encoded byte length"))
}

impl StoredAssertion {
    /// Returns this assertion's keyset cursor identity.
    #[must_use]
    pub const fn assertion_ref(&self) -> AssertionRef {
        stored_assertion_ref(self)
    }
}

/// The cursor identity of `assertion`.
#[must_use]
pub const fn stored_assertion_ref(assertion: &StoredAssertion) -> AssertionRef {
    let id = assertion.record.content_id();
    AssertionRef {
        graph: *assertion.graph.as_bytes(),
        tag: id.profile().tag(),
        digest: *id.digest(),
        index: assertion.index,
    }
}

/// The capability scope a keyset cursor binds: a hash of the readable
/// graphs, ascending.
#[must_use]
pub fn scope_hash(readable: &[[u8; 32]]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(SCOPE_DOMAIN);
    for graph in readable {
        hasher.update(graph);
    }
    *hasher.finalize().as_bytes()
}

/// Positions in [`Snapshot::assertions`], per graph, ascending.
type GraphLists = BTreeMap<[u8; 32], Vec<usize>>;

/// Subject, predicate and object position numbers in an [`AssertionKey`].
pub(super) const SUBJECT: usize = 0;
const PREDICATE: usize = 1;
pub(super) const OBJECT: usize = 2;

/// A fixed set of verified assertions, read at one frontier.
#[derive(Debug, Clone)]
pub struct Snapshot {
    frontier: Frontier,
    /// Per-graph logical frontier digests, keyed by logical graph id in
    /// ascending order. Folding a subset yields a policy-scoped frontier
    /// in `O(|readable graphs|)` without scanning assertions.
    graph_frontiers: BTreeMap<[u8; 32], [u8; 32]>,
    assertions: Vec<(AssertionKey, StoredAssertion)>,
    /// Every assertion, by graph.
    by_graph: GraphLists,
    /// For subject, predicate and object: term bytes to the assertions
    /// holding that term there, by graph.
    by_term: [HashMap<Vec<u8>, GraphLists>; 3],
    /// Each assertion's position, by its cursor identity.
    by_id: HashMap<AssertionRef, usize>,
}

/// Fold an ascending sequence of `(graph_id, graph_digest)` pairs into
/// a [`Frontier`].
#[must_use]
pub fn fold_frontiers<'a>(entries: impl Iterator<Item = (&'a [u8; 32], &'a [u8; 32])>) -> Frontier {
    let mut hasher = blake3::Hasher::new();
    hasher.update(FRONTIER_DOMAIN);
    for (graph, digest) in entries {
        hasher.update(graph);
        hasher.update(digest);
    }
    Frontier(*hasher.finalize().as_bytes())
}

impl Snapshot {
    /// A snapshot of `assertions`. Entries with the same `(graph, record,
    /// index)` are kept once, so an assertion in one graph never shadows
    /// an assertion in another. Each non-empty logical graph's frontier
    /// is the BLAKE3 hash of its sorted assertion ids, and the snapshot's
    /// frontier folds those per-graph frontiers in graph-id order, so it
    /// is the same whatever order the assertions arrive in.
    #[must_use]
    pub fn new(assertions: Vec<StoredAssertion>) -> Self {
        let mut keyed: Vec<(AssertionKey, StoredAssertion)> = assertions
            .into_iter()
            .map(|a| (assertion_key(&a), a))
            .collect();
        keyed.sort_by(|a, b| (a.0.0, a.0.2, &a.0.1).cmp(&(b.0.0, b.0.2, &b.0.1)));
        keyed.dedup_by(|a, b| a.0.0 == b.0.0 && a.0.2 == b.0.2);
        let mut graph_frontiers = BTreeMap::new();
        for group in keyed.chunk_by(|a, b| a.0.0 == b.0.0) {
            if let Some(((graph, _, _), _)) = group.first() {
                let mut gh = blake3::Hasher::new();
                gh.update(GRAPH_FRONTIER_DOMAIN);
                gh.update(graph);
                for ((_, _, (tag, digest, assertion_index)), _) in group {
                    gh.update(&[*tag]);
                    gh.update(digest);
                    gh.update(&assertion_index.to_be_bytes());
                }
                graph_frontiers.insert(*graph, *gh.finalize().as_bytes());
            }
        }
        let frontier = fold_frontiers(graph_frontiers.iter());
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        let mut by_graph = GraphLists::new();
        let mut by_term: [HashMap<Vec<u8>, GraphLists>; 3] = Default::default();
        let mut by_id = HashMap::with_capacity(keyed.len());
        for (at, (key, _)) in keyed.iter().enumerate() {
            by_id.insert(assertion_ref(key), at);
            let (graph, terms, _) = key;
            by_graph.entry(*graph).or_default().push(at);
            for (index, term) in by_term.iter_mut().zip(terms) {
                index
                    .entry(term.clone())
                    .or_default()
                    .entry(*graph)
                    .or_default()
                    .push(at);
            }
        }
        Self {
            frontier,
            graph_frontiers,
            assertions: keyed,
            by_graph,
            by_term,
            by_id,
        }
    }

    /// The candidate lists for `pattern` under `bindings`, one per
    /// graph, in `graphs` order: the shortest of the lists its known
    /// terms name, or every assertion in those graphs. A pattern naming
    /// an unauthorized graph yields no candidates (used under
    /// [`DisclosureProfile::LowDisclosure`]).
    fn candidates(
        &self,
        pattern: &TriplePattern,
        bindings: &Bindings,
        graphs: &[[u8; 32]],
        policy: &dyn GraphReadPolicy,
    ) -> Vec<&[usize]> {
        let named;
        let graphs = match &pattern.graph {
            Some(graph) if policy.may_read(graph) => {
                named = [*graph.as_bytes()];
                &named[..]
            }
            Some(_) => &[],
            None => graphs,
        };
        if graphs.is_empty() {
            return Vec::new();
        }
        let mut best: Option<(Vec<&[usize]>, u64)> = None;
        for (position, at) in [
            (SUBJECT, &pattern.subject),
            (OBJECT, &pattern.object),
            (PREDICATE, &pattern.predicate),
        ] {
            let known = match at {
                None => None,
                Some(TermPattern::Exact(term)) => Some(term),
                Some(TermPattern::Var(var)) => bindings.get(var),
            };
            let Some(term) = known else { continue };
            let bytes = term.to_bytes().unwrap_or_default();
            let found = graph_lists(self.by_term[position].get(bytes.as_slice()), graphs);
            if best.as_ref().is_none_or(|(_, count)| found.1 < *count) {
                best = Some(found);
            }
        }
        best.unwrap_or_else(|| graph_lists(Some(&self.by_graph), graphs))
            .0
    }

    /// Whether two graph-qualified assertions share one feed support id.
    pub(super) fn has_duplicate_supports(&self) -> bool {
        let mut seen = HashMap::with_capacity(self.assertions.len());
        self.assertions.iter().any(|(_, assertion)| {
            let key = (*assertion.record.content_id().digest(), assertion.index);
            seen.insert(key, ()).is_some()
        })
    }

    /// The stored assertions, without cloning the snapshot's query indexes.
    pub(super) fn stored_assertions(&self) -> Vec<StoredAssertion> {
        self.assertions
            .iter()
            .map(|(_, assertion)| assertion.clone())
            .collect()
    }

    /// Assertions present in this snapshot but not `previous`, followed by
    /// assertions present in `previous` but not this snapshot.
    pub(super) fn changed_assertions(
        &self,
        previous: &[StoredAssertion],
    ) -> (Vec<StoredAssertion>, Vec<StoredAssertion>) {
        let previous_by_id: HashMap<_, _> = previous
            .iter()
            .map(|assertion| (stored_assertion_ref(assertion), assertion))
            .collect();
        let added = self
            .assertions
            .iter()
            .filter(|(key, _)| {
                previous_by_id
                    .get(&assertion_ref(key))
                    .is_none_or(|previous| assertion_key(previous) != *key)
            })
            .map(|(_, assertion)| assertion.clone())
            .collect();
        let removed = previous
            .iter()
            .filter(|assertion| {
                self.by_id
                    .get(&stored_assertion_ref(assertion))
                    .is_none_or(|&at| self.assertions[at].0 != assertion_key(assertion))
            })
            .cloned()
            .collect();
        (added, removed)
    }

    /// The graphs in this snapshot `policy` may read, ascending.
    // Same name as the `TriplePatternSource` method below on purpose:
    // this is the infallible inherent core, and the trait
    // implementation is the fallible adapter that delegates to it.
    #[allow(clippy::same_name_method)]
    pub(super) fn readable_graphs(&self, policy: &dyn GraphReadPolicy) -> Vec<[u8; 32]> {
        self.by_graph
            .keys()
            .filter(|graph| policy.may_read(&LogicalGraphId::new(**graph)))
            .copied()
            .collect()
    }

    /// For each of `graphs`, the positions of the assertions holding
    /// `term` (canonical bytes) at `position` ([`SUBJECT`], [`OBJECT`]),
    /// ascending.
    pub(super) fn term_lists(
        &self,
        position: usize,
        term: &[u8],
        graphs: &[[u8; 32]],
    ) -> Vec<&[usize]> {
        graph_lists(self.by_term[position].get(term), graphs).0
    }

    /// The assertion at `at`, a position a list of this snapshot named.
    pub(super) fn assertion_at(&self, at: usize) -> &StoredAssertion {
        &self.assertions[at].1
    }

    /// Fold the precomputed frontiers of `graphs` (which must be sorted
    /// ascending and deduplicated).
    pub(super) fn frontier_for_graphs(&self, graphs: &[[u8; 32]]) -> Frontier {
        fold_frontiers(
            graphs
                .iter()
                .filter_map(|graph| self.graph_frontiers.get_key_value(graph)),
        )
    }

    /// The snapshot's frontier across all graphs it contains.
    #[must_use]
    pub const fn frontier(&self) -> Frontier {
        self.frontier
    }

    /// The frontier of the subgraph visible to `policy`.
    ///
    /// Computed in `O(|readable graphs|)` from precomputed per-graph
    /// digests. Equals [`Self::frontier`] byte-for-byte when `policy`
    /// may read every graph present in the snapshot, and is completely
    /// invariant to assertions in unreadable graphs.
    // Same name as the `TriplePatternSource` method below on purpose:
    // this is the infallible inherent core, and the trait
    // implementation is the fallible adapter that delegates to it.
    #[allow(clippy::same_name_method)]
    #[must_use]
    pub fn visible_frontier(&self, policy: &dyn GraphReadPolicy) -> Frontier {
        fold_frontiers(
            self.graph_frontiers
                .iter()
                .filter(|(graph, _)| policy.may_read(&LogicalGraphId::new(**graph))),
        )
    }

    /// The frontier of a single logical `graph` in this snapshot.
    ///
    /// Equals [`Self::visible_frontier`] for a policy that reads only
    /// `graph`, and is invariant to assertions in every other graph.
    #[must_use]
    pub fn graph_frontier(&self, graph: &LogicalGraphId) -> Frontier {
        fold_frontiers(
            self.graph_frontiers
                .get_key_value(graph.as_bytes())
                .into_iter(),
        )
    }

    /// How many assertions it holds.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.assertions.len()
    }

    /// Whether it holds none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.assertions.is_empty()
    }
}

/// Canonical term bytes for one triple-pattern probe (`None` = wildcard).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ByteTriplePattern<'a> {
    /// Restrict to one logical graph (`None` = all readable graphs).
    pub graph: Option<[u8; 32]>,
    /// Canonical subject term bytes (`None` = wildcard).
    pub subject: Option<&'a [u8]>,
    /// Canonical predicate term bytes (`None` = wildcard).
    pub predicate: Option<&'a [u8]>,
    /// Canonical object term bytes (`None` = wildcard).
    pub object: Option<&'a [u8]>,
}

/// One bounded page returned by [`TriplePatternSource::scan_pattern`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternScanPage {
    /// Matching assertions in canonical scan order.
    pub rows: Vec<StoredAssertion>,
    /// Opaque keyset token to resume after the last returned row (`None` if complete).
    pub next_after: Option<Vec<u8>>,
    /// Index rows examined during this scan.
    pub scanned_steps: u64,
}

/// Store-agnostic bounded triple-pattern lookup port (`Snapshot`, `GraphIndex`, overlays).
pub trait TriplePatternSource {
    /// Non-empty logical graphs readable under `policy`, ascending.
    ///
    /// # Errors
    ///
    /// [`QueryError`] on store failure.
    fn readable_graphs(&self, policy: &dyn GraphReadPolicy) -> Result<Vec<[u8; 32]>, QueryError>;
    /// Policy-scoped frontier across readable graphs only.
    ///
    /// # Errors
    ///
    /// [`QueryError`] on store failure.
    fn visible_frontier(&self, policy: &dyn GraphReadPolicy) -> Result<Frontier, QueryError>;
    /// Bounded SPO/POS/OSP pattern scan under `policy`, seeking past `after` if given.
    ///
    /// # Errors
    ///
    /// [`QueryError`] on invalid limit, bad token, unauthorized graph, or store failure.
    fn scan_pattern(
        &self,
        pattern: &ByteTriplePattern<'_>,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<PatternScanPage, QueryError>;
    /// Bounded existence probe returning `(exists, scanned_steps)`.
    ///
    /// # Errors
    ///
    /// [`QueryError`] on unauthorized graph or store failure.
    fn contains_pattern(
        &self,
        pattern: &ByteTriplePattern<'_>,
        policy: &dyn GraphReadPolicy,
    ) -> Result<(bool, u64), QueryError> {
        let page = self.scan_pattern(pattern, policy, None, 1)?;
        Ok((!page.rows.is_empty(), page.scanned_steps))
    }
    /// Resolves an [`AssertionRef`] back to its stored assertion if present and readable.
    ///
    /// # Errors
    ///
    /// [`QueryError`] on store failure.
    fn lookup_assertion(
        &self,
        id: &AssertionRef,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Option<StoredAssertion>, QueryError>;
    /// Resolves all active assertions sharing `id`'s `(graph, tag, digest, index)`.
    /// Defaults to [`Self::lookup_assertion`] (at most one entry).
    ///
    /// # Errors
    ///
    /// [`QueryError`] on store failure.
    fn lookup_assertions(
        &self,
        id: &AssertionRef,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Vec<StoredAssertion>, QueryError> {
        Ok(self.lookup_assertion(id, policy)?.into_iter().collect())
    }
    /// Builds an opaque resume token for `assertion` under `pattern`.
    ///
    /// # Errors
    ///
    /// [`QueryError`] on encoding or store failure.
    fn resume_token(
        &self,
        assertion: &StoredAssertion,
        pattern: &ByteTriplePattern<'_>,
        inclusive: bool,
    ) -> Result<Option<Vec<u8>>, QueryError> {
        let _ = (assertion, pattern, inclusive);
        Ok(None)
    }
}

impl<T: TriplePatternSource + ?Sized> TriplePatternSource for &T {
    fn readable_graphs(&self, p: &dyn GraphReadPolicy) -> Result<Vec<[u8; 32]>, QueryError> {
        (*self).readable_graphs(p)
    }
    fn visible_frontier(&self, p: &dyn GraphReadPolicy) -> Result<Frontier, QueryError> {
        (*self).visible_frontier(p)
    }
    fn scan_pattern(
        &self,
        pat: &ByteTriplePattern<'_>,
        p: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<PatternScanPage, QueryError> {
        (*self).scan_pattern(pat, p, after, limit)
    }
    fn contains_pattern(
        &self,
        pat: &ByteTriplePattern<'_>,
        p: &dyn GraphReadPolicy,
    ) -> Result<(bool, u64), QueryError> {
        (*self).contains_pattern(pat, p)
    }
    fn lookup_assertion(
        &self,
        id: &AssertionRef,
        p: &dyn GraphReadPolicy,
    ) -> Result<Option<StoredAssertion>, QueryError> {
        (*self).lookup_assertion(id, p)
    }
    fn lookup_assertions(
        &self,
        id: &AssertionRef,
        p: &dyn GraphReadPolicy,
    ) -> Result<Vec<StoredAssertion>, QueryError> {
        (*self).lookup_assertions(id, p)
    }
    fn resume_token(
        &self,
        a: &StoredAssertion,
        pat: &ByteTriplePattern<'_>,
        inc: bool,
    ) -> Result<Option<Vec<u8>>, QueryError> {
        (*self).resume_token(a, pat, inc)
    }
}

fn encode_snapshot_seek(inclusive: bool, at: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(9);
    out.push(u8::from(inclusive));
    out.extend_from_slice(&(at as u64).to_be_bytes());
    out
}

#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
fn decode_snapshot_seek(token: &[u8]) -> Result<(bool, usize), QueryError> {
    if token.len() != 9 || token[0] > 1 {
        return Err(QueryError::CursorMismatch);
    }
    let idx: [u8; 8] = token[1..9]
        .try_into()
        .map_err(|_| QueryError::CursorMismatch)?;
    let at = usize::try_from(u64::from_be_bytes(idx)).map_err(|_| QueryError::CursorMismatch)?;
    Ok((token[0] == 1, at))
}

impl Snapshot {
    fn scoped_graphs(
        &self,
        graph: Option<[u8; 32]>,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Vec<[u8; 32]>, QueryError> {
        match graph {
            Some(g) if !policy.may_read(&LogicalGraphId::new(g)) => {
                if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
                    return Err(QueryError::UnauthorizedGraph);
                }
                Ok(Vec::new())
            }
            Some(g) => Ok(vec![g]),
            None => Ok(self.readable_graphs(policy)),
        }
    }

    fn byte_candidates(
        &self,
        pattern: &ByteTriplePattern<'_>,
        graphs: &[[u8; 32]],
    ) -> Vec<&[usize]> {
        if graphs.is_empty() {
            return Vec::new();
        }
        let mut best: Option<(Vec<&[usize]>, u64)> = None;
        for (pos, bytes) in [
            (SUBJECT, pattern.subject),
            (OBJECT, pattern.object),
            (PREDICATE, pattern.predicate),
        ] {
            let Some(bytes) = bytes else { continue };
            let found = graph_lists(self.by_term[pos].get(bytes), graphs);
            if best.as_ref().is_none_or(|(_, c)| found.1 < *c) {
                best = Some(found);
            }
        }
        best.unwrap_or_else(|| graph_lists(Some(&self.by_graph), graphs))
            .0
    }

    fn key_matches_bytes(&self, at: usize, pattern: &ByteTriplePattern<'_>) -> bool {
        let terms = &self.assertions[at].0.1;
        pattern.subject.is_none_or(|s| terms[SUBJECT] == s)
            && pattern.predicate.is_none_or(|p| terms[PREDICATE] == p)
            && pattern.object.is_none_or(|o| terms[OBJECT] == o)
    }
}

impl TriplePatternSource for Snapshot {
    fn readable_graphs(&self, p: &dyn GraphReadPolicy) -> Result<Vec<[u8; 32]>, QueryError> {
        Ok(self.readable_graphs(p))
    }
    fn visible_frontier(&self, p: &dyn GraphReadPolicy) -> Result<Frontier, QueryError> {
        Ok(self.visible_frontier(p))
    }
    fn scan_pattern(
        &self,
        pattern: &ByteTriplePattern<'_>,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<PatternScanPage, QueryError> {
        if limit == 0 {
            return Err(QueryError::InvalidPattern("limit must be at least 1"));
        }
        let graphs = self.scoped_graphs(pattern.graph, policy)?;
        let seek = after.map(decode_snapshot_seek).transpose()?;
        let (mut rows, mut scanned_steps, mut last_at, mut more) = (Vec::new(), 0_u64, None, false);
        'outer: for list in self.byte_candidates(pattern, &graphs) {
            let start = match seek {
                Some((true, b)) => list.partition_point(|&at| at < b),
                Some((false, b)) => list.partition_point(|&at| at <= b),
                None => 0,
            };
            for &at in &list[start..] {
                scanned_steps += 1;
                if self.key_matches_bytes(at, pattern) {
                    if rows.len() == limit {
                        more = true;
                        break 'outer;
                    }
                    rows.push(self.assertions[at].1.clone());
                    last_at = Some(at);
                }
            }
        }
        Ok(PatternScanPage {
            rows,
            next_after: if more {
                last_at.map(|at| encode_snapshot_seek(false, at))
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
    ) -> Result<(bool, u64), QueryError> {
        let graphs = self.scoped_graphs(pattern.graph, policy)?;
        let mut scanned_steps = 0_u64;
        for list in self.byte_candidates(pattern, &graphs) {
            for &at in list {
                scanned_steps += 1;
                if self.key_matches_bytes(at, pattern) {
                    return Ok((true, scanned_steps));
                }
            }
        }
        Ok((false, scanned_steps))
    }
    fn lookup_assertion(
        &self,
        id: &AssertionRef,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Option<StoredAssertion>, QueryError> {
        if !policy.may_read(&LogicalGraphId::new(id.graph)) {
            return Ok(None);
        }
        Ok(self.by_id.get(id).map(|&at| self.assertions[at].1.clone()))
    }
    fn resume_token(
        &self,
        assertion: &StoredAssertion,
        _pat: &ByteTriplePattern<'_>,
        inclusive: bool,
    ) -> Result<Option<Vec<u8>>, QueryError> {
        Ok(self
            .by_id
            .get(&stored_assertion_ref(assertion))
            .map(|&at| encode_snapshot_seek(inclusive, at)))
    }
}

/// `source`'s list for each of `graphs`, and their total length.
fn graph_lists<'a>(source: Option<&'a GraphLists>, graphs: &[[u8; 32]]) -> (Vec<&'a [usize]>, u64) {
    let lists: Vec<&[usize]> = graphs
        .iter()
        .map(|graph| {
            source
                .and_then(|by_graph| by_graph.get(graph))
                .map_or(&[][..], Vec::as_slice)
        })
        .collect();
    let count = lists.iter().map(|list| list.len() as u64).sum();
    (lists, count)
}

/// One matched assertion, with its provenance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Matched {
    /// The record the triple was signed in.
    pub record: EnvelopeId,
    /// Its position in that record.
    pub index: u32,
    /// The evidence that record names, if any.
    pub source_record: Option<EnvelopeId>,
}

/// One result row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The projected variables' terms, in projection order.
    pub values: Vec<Term>,
    /// The assertion each pattern matched, in pattern order.
    pub matched: Vec<Matched>,
}

/// What a page cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cost {
    /// Index steps taken.
    pub scanned: u64,
    /// Rows returned.
    pub returned: u32,
}

/// One page of results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryPage {
    /// The rows, in the stable order.
    pub rows: Vec<Row>,
    /// Present when more rows follow.
    pub next_cursor: Option<Cursor>,
    /// The frontier the page was read at.
    pub snapshot: Frontier,
    /// True only on the last page of a fully evaluated result.
    pub complete: bool,
    /// What the page cost.
    pub cost: Cost,
}

/// Why a query was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryError {
    /// The query is not well formed.
    InvalidPattern(&'static str),
    /// A pattern names a graph the caller may not read.
    UnauthorizedGraph,
    /// The cursor was issued at another snapshot frontier.
    CursorExpired,
    /// The cursor is for another query, or not a cursor.
    CursorMismatch,
    /// Evaluation ran past the profile's step budget.
    BudgetExceeded {
        /// Steps taken before stopping.
        scanned: u64,
    },
}

impl QueryError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::InvalidPattern(_) => "invalid_pattern",
            Self::UnauthorizedGraph => "unauthorized_graph",
            Self::CursorExpired => "cursor_expired",
            Self::CursorMismatch => "cursor_mismatch",
            Self::BudgetExceeded { .. } => "budget_exceeded",
        }
    }
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPattern(why) => write!(f, "invalid query: {why}"),
            Self::UnauthorizedGraph => write!(f, "query names a graph the caller may not read"),
            Self::CursorExpired => write!(f, "cursor is for another snapshot"),
            Self::CursorMismatch => write!(f, "cursor is for another query"),
            Self::BudgetExceeded { scanned } => {
                write!(f, "query stopped after {scanned} steps, over budget")
            }
        }
    }
}

impl std::error::Error for QueryError {}

impl From<CursorError> for QueryError {
    fn from(error: CursorError) -> Self {
        match error {
            CursorError::Expired => Self::CursorExpired,
            CursorError::Mismatch => Self::CursorMismatch,
        }
    }
}

fn pattern_value(position: Option<&TermPattern>) -> Value {
    match position {
        None => Value::Null,
        Some(TermPattern::Exact(term)) => {
            Value::Array(vec![Value::UInt(0), term.to_value().unwrap_or(Value::Null)])
        }
        Some(TermPattern::Var(var)) => {
            Value::Array(vec![Value::UInt(1), Value::Text(var.0.clone())])
        }
    }
}

impl Query {
    /// A digest of what the query asks (patterns and projection, not the
    /// page size or cursor), which a cursor is bound to.
    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        let patterns = self
            .patterns
            .iter()
            .map(|p| {
                Value::Array(vec![
                    p.graph
                        .map_or(Value::Null, |g| Value::Bytes(g.as_bytes().to_vec())),
                    pattern_value(p.subject.as_ref()),
                    pattern_value(p.predicate.as_ref()),
                    pattern_value(p.object.as_ref()),
                ])
            })
            .collect();
        let projection = self
            .projection
            .iter()
            .map(|v| Value::Text(v.0.clone()))
            .collect();
        let bytes = encode_canonical(&Value::Array(vec![
            Value::Array(patterns),
            Value::Array(projection),
        ]))
        .unwrap_or_default();
        let mut hasher = blake3::Hasher::new();
        hasher.update(QUERY_DOMAIN);
        hasher.update(&bytes);
        *hasher.finalize().as_bytes()
    }

    fn mentions(&self, var: &Variable) -> bool {
        self.patterns.iter().any(|p| {
            [&p.subject, &p.predicate, &p.object]
                .into_iter()
                .any(|pos| matches!(pos, Some(TermPattern::Var(v)) if v == var))
        })
    }
}

type Bindings = BTreeMap<Variable, Term>;

fn bind(position: Option<&TermPattern>, term: &Term, bindings: &mut Bindings) -> bool {
    match position {
        None => true,
        Some(TermPattern::Exact(want)) => want == term,
        Some(TermPattern::Var(var)) => {
            if let Some(bound) = bindings.get(var) {
                return bound == term;
            }
            bindings.insert(var.clone(), term.clone());
            true
        }
    }
}

/// Returns whether `assertion` matches `pattern`, extending `bindings` on success.
#[must_use]
pub fn assertion_matches_pattern(
    pattern: &TriplePattern,
    assertion: &StoredAssertion,
    bindings: &mut BTreeMap<Variable, Term>,
) -> bool {
    matches(pattern, assertion, bindings)
}

fn matches(pattern: &TriplePattern, assertion: &StoredAssertion, bindings: &mut Bindings) -> bool {
    pattern.graph.is_none_or(|g| g == assertion.graph)
        && bind(
            pattern.subject.as_ref(),
            &assertion.triple.subject,
            bindings,
        )
        && bind(
            pattern.predicate.as_ref(),
            &assertion.triple.predicate,
            bindings,
        )
        && bind(pattern.object.as_ref(), &assertion.triple.object, bindings)
}

/// Runs one page of `query` over `snapshot`.
///
/// Authority (#18874): `policy` is consulted fresh on every call,
/// including cursor resumes — the policy passed at resume time is the
/// authority of record for that page. A cursor supplies position only
/// and no independent authority, and (cursor formats v2 and v3) it binds
/// the [`GraphReadPolicy::authority_generation`] it was issued under: if
/// the resume-time policy reports a different generation, the resume
/// is refused as [`QueryError::CursorExpired`] instead of serving a
/// page under stale authority.
///
/// # Errors
///
/// [`QueryError`] for a malformed query, an unreadable named graph, a
/// cursor for another query or snapshot, or a blown step budget.
pub fn run(
    query: &Query,
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
) -> Result<QueryPage, QueryError> {
    run_inner(query, snapshot, policy, profile, None)
}

/// Runs one page of `query` against any [`TriplePatternSource`] without copying the store into a [`Snapshot`].
///
/// # Errors
///
/// [`QueryError`] for a malformed query, an unreadable named graph, a mismatched or expired cursor,
/// a blown step budget, or store failure.
pub fn run_with_source(
    query: &Query,
    source: &dyn TriplePatternSource,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
) -> Result<QueryPage, QueryError> {
    run_source_inner(query, source, policy, profile, None)
}

/// Run the query while restricting one pattern position to `assertion`.
/// Used by live query feeds to re-evaluate only matches touched by a change.
///
/// # Errors
///
/// Returns the same validation, authority, cursor and budget errors as [`run`].
pub(super) fn run_with_assertion(
    query: &Query,
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    position: usize,
    assertion: &StoredAssertion,
) -> Result<QueryPage, QueryError> {
    run_inner(
        query,
        snapshot,
        policy,
        profile,
        Some((position, assertion)),
    )
}

/// Source-backed equivalent of [`run_with_assertion`] for incremental live feeds.
///
/// # Errors
///
/// Returns the same validation, authority, cursor and budget errors as [`run_with_source`].
pub(super) fn run_with_assertion_source(
    query: &Query,
    source: &dyn TriplePatternSource,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    position: usize,
    assertion: &StoredAssertion,
) -> Result<QueryPage, QueryError> {
    run_source_inner(query, source, policy, profile, Some((position, assertion)))
}

fn resolve_term_bytes(
    pos: Option<&TermPattern>,
    bindings: &Bindings,
) -> Result<Option<Vec<u8>>, QueryError> {
    match pos {
        None => Ok(None),
        Some(TermPattern::Exact(term)) => Ok(Some(canonical_term_bytes(term)?)),
        Some(TermPattern::Var(var)) => match bindings.get(var) {
            Some(term) => Ok(Some(canonical_term_bytes(term)?)),
            None => Ok(None),
        },
    }
}

fn validate_and_authorize(
    query: &Query,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
) -> Result<u32, QueryError> {
    if query.patterns.is_empty() {
        return Err(QueryError::InvalidPattern("a query needs a pattern"));
    }
    if query.patterns.len() > MAX_PATTERNS {
        return Err(QueryError::InvalidPattern("too many patterns"));
    }
    if !query.projection.iter().all(|var| query.mentions(var)) {
        return Err(QueryError::InvalidPattern(
            "projected variable is not in any pattern",
        ));
    }
    let limit = query.limit.unwrap_or(profile.page_default);
    if limit == 0 || limit > profile.row_ceiling {
        return Err(QueryError::InvalidPattern(
            "limit must be 1 to the profile's row ceiling",
        ));
    }
    if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized
        && query
            .patterns
            .iter()
            .filter_map(|p| p.graph.as_ref())
            .any(|g| !policy.may_read(g))
    {
        return Err(QueryError::UnauthorizedGraph);
    }
    Ok(limit)
}

fn run_source_inner(
    query: &Query,
    source: &dyn TriplePatternSource,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    forced_match: Option<(usize, &StoredAssertion)>,
) -> Result<QueryPage, QueryError> {
    let limit = validate_and_authorize(query, policy, profile)?;
    let readable = source.readable_graphs(policy)?;
    let frontier = source.visible_frontier(policy)?;
    let (digest, generation, scope) = (
        query.digest(),
        policy.authority_generation(),
        scope_hash(&readable),
    );

    let after: Option<Vec<StoredAssertion>> = match &query.cursor {
        Some(cursor) => {
            let (last, disambig) =
                resume_keyset_maybe_disambig(cursor, frontier, digest, generation, scope)?;
            if last.len() != query.patterns.len() {
                return Err(QueryError::CursorMismatch);
            }
            let mut resolved = Vec::with_capacity(last.len());
            for (i, id) in last.iter().enumerate() {
                if readable.binary_search(&id.graph).is_err() {
                    return Err(QueryError::CursorMismatch);
                }
                let cands = source.lookup_assertions(id, policy)?;
                let chosen = match disambig.as_ref().map(|d| d[i]) {
                    Some(expected) => cands
                        .into_iter()
                        .find(|a| assertion_triple_digest(&a.triple) == expected)
                        .ok_or(QueryError::CursorMismatch)?,
                    None if cands.len() == 1 => {
                        cands.into_iter().next().ok_or(QueryError::CursorMismatch)?
                    }
                    None => return Err(QueryError::CursorMismatch),
                };
                resolved.push(chosen);
            }
            Some(resolved)
        }
        None => None,
    };

    let (wanted, last_pos, mut scanned) = (u64::from(limit), query.patterns.len() - 1, 0_u64);
    let mut partial: Vec<(Vec<StoredAssertion>, Bindings, bool)> =
        vec![(Vec::new(), Bindings::new(), after.is_some())];
    if let Some((pos, assertion)) = forced_match {
        if pos >= query.patterns.len() {
            return Err(QueryError::InvalidPattern("assertion pattern out of range"));
        }
        let mut b = Bindings::new();
        let target_digest = assertion_triple_digest(&assertion.triple);
        let exists = policy.may_read(&assertion.graph)
            && source
                .lookup_assertions(&stored_assertion_ref(assertion), policy)?
                .into_iter()
                .any(|cand| assertion_triple_digest(&cand.triple) == target_digest);
        if !exists || !matches(&query.patterns[pos], assertion, &mut b) {
            partial.clear();
        } else {
            partial = vec![(Vec::new(), b, after.is_some())];
        }
    }

    for (position, pattern) in query.patterns.iter().enumerate() {
        let mut next = Vec::new();
        let bound = after.as_ref().map(|items| &items[position]);
        'rows: for (chosen, bindings, tight) in &partial {
            if let Some((forced_pos, assertion)) = forced_match
                && forced_pos == position
            {
                if !policy.may_read(&assertion.graph) {
                    continue;
                }
                let target_digest = assertion_triple_digest(&assertion.triple);
                let Some(live) = source
                    .lookup_assertions(&stored_assertion_ref(assertion), policy)?
                    .into_iter()
                    .find(|cand| assertion_triple_digest(&cand.triple) == target_digest)
                else {
                    continue;
                };
                if bound.is_some_and(|b| {
                    *tight
                        && if position == last_pos {
                            assertion_key(&live) <= assertion_key(b)
                        } else {
                            assertion_key(&live) < assertion_key(b)
                        }
                }) {
                    continue;
                }
                scanned += 1;
                if scanned > profile.max_steps {
                    return Err(QueryError::BudgetExceeded { scanned });
                }
                let mut ext = bindings.clone();
                if matches(pattern, &live, &mut ext) {
                    let same = bound.is_some_and(|b| assertion_key(b) == assertion_key(&live));
                    let mut path = chosen.clone();
                    path.push(live);
                    next.push((path, ext, *tight && same));
                    if position == last_pos && next.len() as u64 > wanted {
                        break 'rows;
                    }
                }
                continue;
            }
            let (sb, pb, ob) = (
                resolve_term_bytes(pattern.subject.as_ref(), bindings)?,
                resolve_term_bytes(pattern.predicate.as_ref(), bindings)?,
                resolve_term_bytes(pattern.object.as_ref(), bindings)?,
            );
            let single;
            let graphs: &[[u8; 32]] = match pattern.graph {
                Some(g) => {
                    if !policy.may_read(&g) {
                        if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
                            return Err(QueryError::UnauthorizedGraph);
                        }
                        continue;
                    }
                    single = [*g.as_bytes()];
                    &single[..]
                }
                None => &readable[..],
            };
            let start_g = match bound {
                Some(b) if *tight => graphs
                    .binary_search(b.graph.as_bytes())
                    .unwrap_or_else(|i| i),
                _ => 0,
            };
            for &gb in &graphs[start_g..] {
                let is_bg = *tight && bound.is_some_and(|b| *b.graph.as_bytes() == gb);
                let byte_pat = ByteTriplePattern {
                    graph: Some(gb),
                    subject: sb.as_deref(),
                    predicate: pb.as_deref(),
                    object: ob.as_deref(),
                };
                let mut token = if is_bg && let Some(b) = bound {
                    source.resume_token(b, &byte_pat, position < last_pos)?
                } else {
                    None
                };
                let used_tok = token.is_some();
                loop {
                    let rem = profile.max_steps.saturating_sub(scanned);
                    let cap = if position == last_pos {
                        wanted
                            .saturating_add(1)
                            .saturating_sub(next.len() as u64)
                            .min(rem + 1)
                            .max(1)
                    } else {
                        (rem + 1).clamp(1, 256)
                    };
                    let page = source.scan_pattern(
                        &byte_pat,
                        policy,
                        token.as_deref(),
                        usize::try_from(cap).unwrap_or(256),
                    )?;
                    if page.rows.is_empty() && page.scanned_steps == 0 {
                        break;
                    }
                    let budget_after = scanned.saturating_add(page.scanned_steps);
                    if budget_after > profile.max_steps {
                        let mut seen_steps = scanned;
                        for cand in &page.rows {
                            seen_steps += 1;
                            if seen_steps > profile.max_steps {
                                return Err(QueryError::BudgetExceeded {
                                    scanned: seen_steps,
                                });
                            }
                            let mut ext = bindings.clone();
                            if matches(pattern, cand, &mut ext) {
                                let same =
                                    bound.is_some_and(|b| assertion_key(b) == assertion_key(cand));
                                let mut path = chosen.clone();
                                path.push(cand.clone());
                                next.push((path, ext, *tight && same));
                                if position == last_pos && next.len() as u64 > wanted {
                                    scanned = seen_steps;
                                    break 'rows;
                                }
                            }
                        }
                        return Err(QueryError::BudgetExceeded {
                            scanned: profile.max_steps + 1,
                        });
                    }
                    scanned = budget_after;
                    for cand in page.rows {
                        if is_bg
                            && !used_tok
                            && let Some(b) = bound
                        {
                            let cmp = assertion_key(&cand).cmp(&assertion_key(b));
                            if (position == last_pos && cmp != std::cmp::Ordering::Greater)
                                || (position < last_pos && cmp == std::cmp::Ordering::Less)
                            {
                                continue;
                            }
                        }
                        let mut ext = bindings.clone();
                        if matches(pattern, &cand, &mut ext) {
                            let same =
                                bound.is_some_and(|b| assertion_key(b) == assertion_key(&cand));
                            let mut path = chosen.clone();
                            path.push(cand);
                            next.push((path, ext, *tight && same));
                            if position == last_pos && next.len() as u64 > wanted {
                                break 'rows;
                            }
                        }
                    }
                    match page.next_after {
                        Some(t) => token = Some(t),
                        None => break,
                    }
                }
            }
        }
        partial = next;
    }

    let total = partial.len() as u64;
    let end = u64::from(limit).min(total);
    let page = &partial[..usize::try_from(end).unwrap_or(partial.len())];
    let rows: Vec<Row> = page
        .iter()
        .map(|(path, bindings, _)| Row {
            values: query
                .projection
                .iter()
                .map(|var| bindings[var].clone())
                .collect(),
            matched: path
                .iter()
                .map(|a| Matched {
                    record: a.record,
                    index: a.index,
                    source_record: a.source_record,
                })
                .collect(),
        })
        .collect();
    let next_cursor = match page.last().filter(|_| end < total) {
        Some((path, _, _)) => {
            let last: Vec<AssertionRef> = path.iter().map(stored_assertion_ref).collect();
            let mut has_collision = false;
            for aref in &last {
                if source.lookup_assertions(aref, policy)?.len() > 1 {
                    has_collision = true;
                    break;
                }
            }
            if has_collision {
                let digests: Vec<[u8; 32]> = path
                    .iter()
                    .map(|a| assertion_triple_digest(&a.triple))
                    .collect();
                Some(encode_keyset_disambig_cursor(
                    frontier, digest, generation, scope, &last, &digests,
                ))
            } else {
                Some(Cursor::keyset(frontier, digest, generation, scope, &last))
            }
        }
        None => None,
    };
    Ok(QueryPage {
        complete: next_cursor.is_none(),
        cost: Cost {
            scanned,
            returned: u32::try_from(rows.len()).unwrap_or(u32::MAX),
        },
        rows,
        next_cursor,
        snapshot: frontier,
    })
}

fn run_inner(
    query: &Query,
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    forced_match: Option<(usize, &StoredAssertion)>,
) -> Result<QueryPage, QueryError> {
    let limit = validate_and_authorize(query, policy, profile)?;

    // The readable graphs, ascending. Assertions are sorted by graph
    // first, so reading each graph's list in this order visits
    // candidates in assertion-key order. The visible frontier folds
    // only these graphs' precomputed digests so unreadable graphs
    // never alter `QueryPage.snapshot` or cursor bytes.
    let readable = snapshot.readable_graphs(policy);
    let frontier = snapshot.frontier_for_graphs(&readable);
    let digest = query.digest();
    let generation = policy.authority_generation();
    let scope = scope_hash(&readable);
    // The positions of the assertions the previous page's last row
    // matched, one per pattern. Every identity must name an assertion
    // in a readable graph of this snapshot; with the frontier and scope
    // already matched, only a forged cursor names anything else.
    let after: Option<Vec<usize>> = match &query.cursor {
        Some(cursor) => {
            let last = cursor.resume_keyset(frontier, digest, generation, scope)?;
            if last.len() != query.patterns.len() {
                return Err(QueryError::CursorMismatch);
            }
            let positions = last
                .iter()
                .map(|id| {
                    readable
                        .binary_search(&id.graph)
                        .ok()
                        .and_then(|_| snapshot.by_id.get(id).copied())
                })
                .collect::<Option<Vec<usize>>>()
                .ok_or(QueryError::CursorMismatch)?;
            Some(positions)
        }
        None => None,
    };

    // Rows through the end of this page, plus one to tell whether more
    // follow: the last pattern stops extending once it has that many.
    let wanted = u64::from(limit);
    let last = query.patterns.len() - 1;
    let mut scanned = 0_u64;
    // Each partial row carries whether its path so far equals the
    // resume row's prefix ("tight"). Only a tight row can extend into
    // rows at or before the resume row, so only it skips candidates:
    // those below the resume row's assertion for this pattern, and at
    // the last pattern that assertion too. Candidate lists ascend, so
    // the skip is a binary search, and skipped candidates cost no step.
    let mut partial: Vec<(Vec<usize>, Bindings, bool)> =
        vec![(Vec::new(), Bindings::new(), after.is_some())];
    if let Some((position, assertion)) = forced_match {
        if position >= query.patterns.len() {
            return Err(QueryError::InvalidPattern(
                "assertion pattern is out of range",
            ));
        }
        let mut bindings = Bindings::new();
        if !policy.may_read(&assertion.graph)
            || !snapshot
                .by_id
                .contains_key(&stored_assertion_ref(assertion))
            || !matches(&query.patterns[position], assertion, &mut bindings)
        {
            partial.clear();
        } else {
            // Bind from the changed assertion before walking patterns in
            // query order. Earlier patterns can then use these values to
            // avoid scanning unrelated joins, while the result and cursor
            // ordering stay unchanged.
            partial = vec![(Vec::new(), bindings, after.is_some())];
        }
    }
    for (position, pattern) in query.patterns.iter().enumerate() {
        let mut next = Vec::new();
        let bound = after.as_ref().map(|after| after[position]);
        'rows: for (chosen, bindings, tight) in &partial {
            if let Some((forced_position, assertion)) = forced_match
                && forced_position == position
            {
                if !policy.may_read(&assertion.graph) {
                    continue;
                }
                let Some(&at) = snapshot.by_id.get(&stored_assertion_ref(assertion)) else {
                    continue;
                };
                let before_resume = bound.is_some_and(|bound| {
                    *tight
                        && if position == last {
                            at <= bound
                        } else {
                            at < bound
                        }
                });
                if before_resume {
                    continue;
                }
                scanned += 1;
                if scanned > profile.max_steps {
                    return Err(QueryError::BudgetExceeded { scanned });
                }
                let mut extended = bindings.clone();
                if matches(pattern, &snapshot.assertions[at].1, &mut extended) {
                    let mut path = chosen.clone();
                    path.push(at);
                    next.push((path, extended, *tight && Some(at) == bound));
                    if position == last && next.len() as u64 > wanted {
                        break 'rows;
                    }
                }
                continue;
            }
            for list in snapshot.candidates(pattern, bindings, &readable, policy) {
                let from = match bound {
                    Some(bound) if *tight && position == last => {
                        list.partition_point(|at| *at <= bound)
                    }
                    Some(bound) if *tight => list.partition_point(|at| *at < bound),
                    _ => 0,
                };
                for &at in &list[from..] {
                    scanned += 1;
                    if scanned > profile.max_steps {
                        return Err(QueryError::BudgetExceeded { scanned });
                    }
                    let mut extended = bindings.clone();
                    if matches(pattern, &snapshot.assertions[at].1, &mut extended) {
                        let mut path = chosen.clone();
                        path.push(at);
                        next.push((path, extended, *tight && Some(at) == bound));
                        if position == last && next.len() as u64 > wanted {
                            break 'rows;
                        }
                    }
                }
            }
        }
        partial = next;
    }
    // Candidates come in assertion-key order and each pass extends the
    // partial rows in order, so `partial` is already in the stable row
    // order: lexicographic over the matched assertions' keys, starting
    // just after the resume row. When the last pass stopped early,
    // `partial` holds exactly `limit + 1` rows, so `end < total` below
    // still says whether more follow.

    let total = partial.len() as u64;
    let end = u64::from(limit).min(total);
    let page = &partial[..usize::try_from(end).unwrap_or(partial.len())];
    let rows: Vec<Row> = page
        .iter()
        .map(|(path, bindings, _)| Row {
            values: query
                .projection
                .iter()
                .map(|var| bindings[var].clone())
                .collect(),
            matched: path
                .iter()
                .map(|at| {
                    let a = &snapshot.assertions[*at].1;
                    Matched {
                        record: a.record,
                        index: a.index,
                        source_record: a.source_record,
                    }
                })
                .collect(),
        })
        .collect();
    let next_cursor = page.last().filter(|_| end < total).map(|(path, _, _)| {
        let last: Vec<AssertionRef> = path
            .iter()
            .map(|at| assertion_ref(&snapshot.assertions[*at].0))
            .collect();
        Cursor::keyset(frontier, digest, generation, scope, &last)
    });
    Ok(QueryPage {
        complete: next_cursor.is_none(),
        cost: Cost {
            scanned,
            returned: u32::try_from(rows.len()).unwrap_or(u32::MAX),
        },
        rows,
        next_cursor,
        snapshot: frontier,
    })
}
