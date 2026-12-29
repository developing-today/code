//! Query capabilities: attenuable references that name one graph read
//! (#18873, IDEA-0500; slice 1 as re-scoped by the refinement verdict
//! on that issue, comment 7371184563).
//!
//! A [`QueryCap`] is a value that names exactly one declared read: one
//! logical graph, one query (by its [`Query::digest`]), one snapshot
//! frontier it was issued at, and an expiry. Presented to [`serve`],
//! it is the only authority the read needs: the wrapper checks the
//! expiry, the query digest, and the frontier pin before the engine
//! runs, and the engine then runs under a read policy that can see
//! the cap's one graph and no other.
//!
//! Two boundaries are deliberate, and both come from the substrate as
//! it exists today:
//!
//! - **The frontier is a per-graph pin, not a ceiling.** The frontier a
//!   query page reports is `id_core::graph::cursor::Frontier`, a hash of
//!   the caller-visible logical graphs' assertions; its byte order carries
//!   no freshness meaning, so "serve anything up to this frontier" is not
//!   a checkable statement. A cap therefore pins the exact logical-graph
//!   frontier (`Snapshot::graph_frontier(&cap.graph)`) it was issued at,
//!   so mutations in unrelated graphs neither invalidate the cap nor leak
//!   through `ServeError::FrontierMismatch`. (The partial-order frontier
//!   of `id_core::freshness` is a different type that the query path never
//!   produces or consumes.)
//! - **Attenuation narrows the expiry only.** The graph, the query
//!   digest, and the frontier pin are fixed at issuance; an attenuated
//!   copy may carry an earlier expiry, never a later one. Serving
//!   strictly less than the original is achieved by issuing a new cap
//!   for a narrower read, not by widening an existing one.
//!
//! Expiry uses the crate's existing idiom: unix seconds as `u64`, and
//! a cap is expired at or after its `expires_at` instant (the same
//! rule `agent_delegation` applies).
//!
//! Slice 2 (#18926) adds the path-set form: a [`QueryPathCap`] names
//! a *set* of declared reads over one graph — a set of query digests
//! under the same frontier pin and expiry — served by
//! [`serve_path`]. Attenuation of the set form narrows membership as
//! well as expiry: a kept digest must already be in the set, so an
//! attenuated path cap serves strictly less than its parent.

use std::collections::BTreeSet;
use std::fmt;

use id_core::graph::cursor::Frontier;
use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, QueryError, QueryPage, Snapshot, run,
};
use id_core::graph::query_budget::{
    BudgetedError, BudgetedSession, ExhaustionJournal, QueryBudget,
};
use id_core::signed_envelope::LogicalGraphId;

use crate::query_policy::ClassifiedQueryContext;

/// An attenuable reference naming one graph read: one logical graph,
/// one declared query by digest, one pinned snapshot frontier, and an
/// expiry instant (unix seconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryCap {
    /// The one logical graph the read may touch.
    pub graph: LogicalGraphId,
    /// The digest of the one declared query the cap serves
    /// ([`Query::digest`]).
    pub query_digest: [u8; 32],
    /// The exact snapshot frontier the cap was issued at. A snapshot
    /// at any other frontier is refused.
    pub frontier_pin: Frontier,
    /// Expiry instant, unix seconds. At or after this instant the cap
    /// serves nothing.
    pub expires_at: u64,
}

impl QueryCap {
    /// Issue a cap for `query` against the graph it is served from,
    /// pinned to `frontier_pin` (normally
    /// [`Snapshot::graph_frontier`] for `graph`), expiring at
    /// `expires_at` (unix seconds). The query digest is taken from the
    /// query itself, so a cap can never name a query other than the
    /// one presented at issuance.
    #[must_use]
    pub fn issue(
        graph: LogicalGraphId,
        query: &Query,
        frontier_pin: Frontier,
        expires_at: u64,
    ) -> Self {
        Self {
            graph,
            query_digest: query.digest(),
            frontier_pin,
            expires_at,
        }
    }

    /// Issue a cap for `query` against `graph`, pinning `graph`'s
    /// logical frontier from `snapshot` ([`Snapshot::graph_frontier`]),
    /// expiring at `expires_at` (unix seconds).
    ///
    /// Pinning the per-graph frontier ensures mutations in unrelated
    /// logical graphs never invalidate this cap or leak through
    /// [`ServeError::FrontierMismatch`].
    #[must_use]
    pub fn issue_for_snapshot(
        graph: LogicalGraphId,
        query: &Query,
        snapshot: &Snapshot,
        expires_at: u64,
    ) -> Self {
        Self::issue(graph, query, snapshot.graph_frontier(&graph), expires_at)
    }

    /// Whether the cap has expired at `now` (unix seconds): at or
    /// after the expiry instant it serves nothing.
    #[must_use]
    pub const fn is_expired(&self, now: u64) -> bool {
        now >= self.expires_at
    }

    /// An attenuated copy of this cap expiring at `expires_at`. The
    /// graph, query digest, and frontier pin are identical by
    /// construction; the only narrowing available is an earlier
    /// expiry, and a later one is refused.
    ///
    /// # Errors
    ///
    /// [`AttenuateError::LaterExpiry`] when `expires_at` is later
    /// than this cap's own expiry.
    pub fn attenuate(&self, expires_at: u64) -> Result<Self, AttenuateError> {
        if expires_at > self.expires_at {
            return Err(AttenuateError::LaterExpiry {
                cap_expires_at: self.expires_at,
                requested: expires_at,
            });
        }
        Ok(Self {
            expires_at,
            ..*self
        })
    }

    /// The read policy this cap presents to the engine: it may read
    /// the cap's one graph, and no other.
    fn policy(&self) -> CapReadPolicy {
        CapReadPolicy { graph: self.graph }
    }
}

/// An attenuable reference naming a set of graph reads: one logical
/// graph, a set of declared queries by digest, one pinned snapshot
/// frontier, and an expiry instant (unix seconds). The path-set form
/// of [`QueryCap`] (slice 2, #18926): where a `QueryCap` serves
/// exactly one named query, a `QueryPathCap` serves any of the
/// queries in its set — and nothing outside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryPathCap {
    /// The one logical graph every named read may touch.
    pub graph: LogicalGraphId,
    /// The digests of the declared queries the cap serves
    /// ([`Query::digest`]). Never empty: an empty path set is
    /// refused at issuance ([`PathIssueError::EmptyPathSet`]).
    pub query_digests: BTreeSet<[u8; 32]>,
    /// The exact snapshot frontier the cap was issued at. A snapshot
    /// at any other frontier is refused.
    pub frontier_pin: Frontier,
    /// Expiry instant, unix seconds. At or after this instant the cap
    /// serves nothing.
    pub expires_at: u64,
}

impl QueryPathCap {
    /// Issue a path cap for `queries` against the graph they are
    /// served from, pinned to `frontier_pin` (normally
    /// [`Snapshot::graph_frontier`] for `graph`), expiring at
    /// `expires_at` (unix seconds). The digests are derived from the
    /// queries themselves, so a cap can never name a query that was
    /// not presented at issuance.
    ///
    /// # Errors
    ///
    /// [`PathIssueError::EmptyPathSet`] when `queries` is empty: a
    /// cap that names no read is not a capability.
    pub fn issue(
        graph: LogicalGraphId,
        queries: &[Query],
        frontier_pin: Frontier,
        expires_at: u64,
    ) -> Result<Self, PathIssueError> {
        if queries.is_empty() {
            return Err(PathIssueError::EmptyPathSet);
        }
        Ok(Self {
            graph,
            query_digests: queries.iter().map(Query::digest).collect(),
            frontier_pin,
            expires_at,
        })
    }

    /// Issue a path cap for `queries` against `graph`, pinning
    /// `graph`'s logical frontier from `snapshot`
    /// ([`Snapshot::graph_frontier`]), expiring at `expires_at` (unix
    /// seconds).
    ///
    /// Pinning the per-graph frontier ensures mutations in unrelated
    /// logical graphs never invalidate this cap or leak through
    /// [`ServeError::FrontierMismatch`].
    ///
    /// # Errors
    ///
    /// [`PathIssueError::EmptyPathSet`] when `queries` is empty: a
    /// cap that names no read is not a capability.
    pub fn issue_for_snapshot(
        graph: LogicalGraphId,
        queries: &[Query],
        snapshot: &Snapshot,
        expires_at: u64,
    ) -> Result<Self, PathIssueError> {
        Self::issue(graph, queries, snapshot.graph_frontier(&graph), expires_at)
    }

    /// The single-query cap as a one-member path set: same graph,
    /// frontier pin, and expiry, with the cap's one digest as the
    /// whole set.
    #[must_use]
    pub fn from_cap(cap: &QueryCap) -> Self {
        Self {
            graph: cap.graph,
            query_digests: BTreeSet::from([cap.query_digest]),
            frontier_pin: cap.frontier_pin,
            expires_at: cap.expires_at,
        }
    }

    /// Whether the cap has expired at `now` (unix seconds): at or
    /// after the expiry instant it serves nothing.
    #[must_use]
    pub const fn is_expired(&self, now: u64) -> bool {
        now >= self.expires_at
    }

    /// Whether the cap names `query` (by digest).
    #[must_use]
    pub fn names(&self, query: &Query) -> bool {
        self.query_digests.contains(&query.digest())
    }

    /// An attenuated copy of this cap serving only the digests in
    /// `keep`, expiring at `expires_at`. Attenuation narrows only:
    /// every kept digest must already be in this cap's set, the kept
    /// set must be non-empty, and the expiry may not move later. The
    /// graph and frontier pin are identical by construction.
    ///
    /// # Errors
    ///
    /// [`PathAttenuateError::EmptySubset`] when `keep` is empty,
    /// [`PathAttenuateError::NotInSet`] when a kept digest is not in
    /// this cap's set, or [`PathAttenuateError::LaterExpiry`] when
    /// `expires_at` is later than this cap's own expiry.
    pub fn attenuate(
        &self,
        keep: &[[u8; 32]],
        expires_at: u64,
    ) -> Result<Self, PathAttenuateError> {
        if keep.is_empty() {
            return Err(PathAttenuateError::EmptySubset);
        }
        for digest in keep {
            if !self.query_digests.contains(digest) {
                return Err(PathAttenuateError::NotInSet { digest: *digest });
            }
        }
        if expires_at > self.expires_at {
            return Err(PathAttenuateError::LaterExpiry {
                cap_expires_at: self.expires_at,
                requested: expires_at,
            });
        }
        Ok(Self {
            graph: self.graph,
            query_digests: keep.iter().copied().collect(),
            frontier_pin: self.frontier_pin,
            expires_at,
        })
    }

    /// The read policy this cap presents to the engine: it may read
    /// the cap's one graph, and no other.
    fn policy(&self) -> CapReadPolicy {
        CapReadPolicy { graph: self.graph }
    }
}

/// Why a path cap was refused at issuance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathIssueError {
    /// A path cap must name at least one query.
    EmptyPathSet,
}

impl fmt::Display for PathIssueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPathSet => {
                write!(f, "a path cap must name at least one query")
            }
        }
    }
}

impl std::error::Error for PathIssueError {}

/// Why a path-cap attenuation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathAttenuateError {
    /// A kept digest is not in the cap's set: attenuation may not
    /// widen the set.
    NotInSet {
        /// The digest that was not in the set.
        digest: [u8; 32],
    },
    /// The kept set is empty: an attenuated cap must still name at
    /// least one query.
    EmptySubset,
    /// An attenuated copy may not outlive the cap it derives from.
    LaterExpiry {
        /// The expiry of the cap being attenuated.
        cap_expires_at: u64,
        /// The later expiry that was requested.
        requested: u64,
    },
}

impl fmt::Display for PathAttenuateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInSet { digest } => write!(
                f,
                "kept digest {} is not in the cap's path set",
                digest.iter().fold(String::new(), |mut acc, byte| {
                    use std::fmt::Write as _;
                    let _ = write!(acc, "{byte:02x}");
                    acc
                })
            ),
            Self::EmptySubset => {
                write!(f, "an attenuated path cap must keep at least one query")
            }
            Self::LaterExpiry {
                cap_expires_at,
                requested,
            } => write!(
                f,
                "attenuated cap expires at {requested}, after the original cap's {cap_expires_at}"
            ),
        }
    }
}

impl std::error::Error for PathAttenuateError {}

/// Why an attenuation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttenuateError {
    /// An attenuated copy may not outlive the cap it derives from.
    LaterExpiry {
        /// The expiry of the cap being attenuated.
        cap_expires_at: u64,
        /// The later expiry that was requested.
        requested: u64,
    },
}

impl fmt::Display for AttenuateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LaterExpiry {
                cap_expires_at,
                requested,
            } => write!(
                f,
                "attenuated cap expires at {requested}, after the original cap's {cap_expires_at}"
            ),
        }
    }
}

impl std::error::Error for AttenuateError {}

const CAP_GRAPH_GENERATION_DOMAIN: &[u8] = b"id/query-cap-graph-gen/v1\0";

/// The engine read policy derived from a [`QueryCap`]: exactly the
/// cap's graph is readable, and its authority generation is bound to
/// that graph so cursors cannot cross between caps for different graphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CapReadPolicy {
    graph: LogicalGraphId,
}

impl GraphReadPolicy for CapReadPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        *graph == self.graph
    }

    fn authority_generation(&self) -> u64 {
        use sha2::{Digest as _, Sha256};

        let mut hasher = Sha256::new();
        hasher.update(CAP_GRAPH_GENERATION_DOMAIN);
        hasher.update(self.graph.as_bytes());
        let digest = hasher.finalize();
        u64::from_be_bytes([
            digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
        ])
    }
}

/// Why a cap-backed serve was refused, or the engine error it
/// surfaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServeError {
    /// The cap had expired at the serve instant.
    Expired,
    /// The presented query is not the query the cap names.
    DigestMismatch,
    /// The presented query's digest is not in the path cap's set.
    DigestNotInSet,
    /// The snapshot is not at the frontier the cap pins.
    FrontierMismatch,
    /// The engine refused or failed the read under the cap's policy.
    Query(QueryError),
}

impl ServeError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Expired => "cap_expired",
            Self::DigestMismatch => "cap_digest_mismatch",
            Self::DigestNotInSet => "cap_digest_not_in_set",
            Self::FrontierMismatch => "cap_frontier_mismatch",
            Self::Query(error) => error.class(),
        }
    }
}

impl fmt::Display for ServeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Expired => write!(f, "query cap has expired"),
            Self::DigestMismatch => {
                write!(f, "query is not the query the cap names")
            }
            Self::DigestNotInSet => {
                write!(f, "query is not in the cap's path set")
            }
            Self::FrontierMismatch => {
                write!(f, "snapshot is not at the frontier the cap pins")
            }
            Self::Query(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ServeError {}

impl From<QueryError> for ServeError {
    fn from(error: QueryError) -> Self {
        Self::Query(error)
    }
}

/// Serve the read `cap` names: check the cap against the presented
/// query, snapshot, and instant, then run the engine under the cap's
/// read policy.
///
/// The checks are ordered so a refusal never reaches the engine: an
/// expired cap, a query whose digest differs from the cap's, and a
/// snapshot at a frontier other than the pin are each refused before
/// [`run`] is called. Under the cap's policy the engine itself
/// refuses any pattern naming another graph with
/// [`QueryError::UnauthorizedGraph`], and assertions outside the
/// cap's graph are never visited.
///
/// # Errors
///
/// [`ServeError`] for an expired cap, a digest or frontier mismatch,
/// or the engine's own refusal of the read.
pub fn serve(
    cap: &QueryCap,
    query: &Query,
    snapshot: &Snapshot,
    profile: &Profile,
    now: u64,
) -> Result<QueryPage, ServeError> {
    if cap.is_expired(now) {
        return Err(ServeError::Expired);
    }
    if query.digest() != cap.query_digest {
        return Err(ServeError::DigestMismatch);
    }
    if snapshot.graph_frontier(&cap.graph) != cap.frontier_pin {
        return Err(ServeError::FrontierMismatch);
    }
    Ok(run(query, snapshot, &cap.policy(), profile)?)
}

const CAP_ID_DOMAIN: &[u8] = b"id/query-cap-id/v1\0";

impl QueryCap {
    /// A stable id for this cap: the capability a [`QueryBudget`] is
    /// charged to and its exhaustion records name. Two caps differing in
    /// any field, an attenuated expiry included, have different ids.
    #[must_use]
    pub fn id(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(CAP_ID_DOMAIN);
        hasher.update(self.graph.as_bytes());
        hasher.update(&self.query_digest);
        hasher.update(&self.frontier_pin.0);
        hasher.update(&self.expires_at.to_le_bytes());
        *hasher.finalize().as_bytes()
    }
}

/// A budget account for reads under `cap` (IDEA-0541, #22865).
#[must_use]
pub fn budget_session(cap: &QueryCap, budget: QueryBudget) -> BudgetedSession {
    BudgetedSession::new(cap.id(), budget)
}

/// Why [`serve_budgeted`] returned no page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetedServeError {
    /// The cap refused the read before the engine or the budget was touched.
    Cap(ServeError),
    /// The budget refused or ran out; an exhaustion is journaled.
    Budget(BudgetedError),
}

impl fmt::Display for BudgetedServeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cap(error) => write!(f, "{error}"),
            Self::Budget(BudgetedError::InvalidBudget) => {
                write!(f, "the query budget allows nothing")
            }
            Self::Budget(BudgetedError::Query(error)) => write!(f, "{error}"),
            Self::Budget(BudgetedError::Exhausted(record)) => write!(
                f,
                "query budget exhausted: {} {} of {}",
                record.dimension.name(),
                record.used,
                record.limit
            ),
        }
    }
}

impl std::error::Error for BudgetedServeError {}

/// Serve the read `cap` names under its declared budget.
///
/// The cap checks of [`serve`] run first, then the page runs through
/// `session` (made with [`budget_session`]), which narrows the engine's
/// limits to what is left of the budget and journals any exhaustion in
/// `journal`.
///
/// # Errors
///
/// [`BudgetedServeError::Cap`] for an expired cap or a digest or frontier
/// mismatch, or [`BudgetedServeError::Budget`] for the budget's refusal or
/// the engine's own.
#[allow(clippy::too_many_arguments)]
pub fn serve_budgeted(
    cap: &QueryCap,
    query: &Query,
    snapshot: &Snapshot,
    profile: &Profile,
    now: u64,
    session: &mut BudgetedSession,
    clock: &mut dyn FnMut() -> u64,
    journal: &mut ExhaustionJournal,
) -> Result<QueryPage, BudgetedServeError> {
    if cap.is_expired(now) {
        return Err(BudgetedServeError::Cap(ServeError::Expired));
    }
    if query.digest() != cap.query_digest {
        return Err(BudgetedServeError::Cap(ServeError::DigestMismatch));
    }
    if snapshot.graph_frontier(&cap.graph) != cap.frontier_pin {
        return Err(BudgetedServeError::Cap(ServeError::FrontierMismatch));
    }
    session
        .run_page(query, snapshot, &cap.policy(), profile, clock, journal)
        .map_err(BudgetedServeError::Budget)
}

/// Serve a query cap under server-resolved graph classifications.
///
/// The cap remains the graph authority; `context` can only narrow that
/// authority by applying its classification, clearance, and origin rules.
/// The ordinary cap checks run before the evaluator, as in [`serve`].
///
/// # Errors
///
/// [`ServeError`] for an expired cap, a digest or frontier mismatch,
/// or the engine's own refusal of the read.
pub fn serve_classified(
    cap: &QueryCap,
    query: &Query,
    snapshot: &Snapshot,
    profile: &Profile,
    now: u64,
    context: &ClassifiedQueryContext<'_>,
) -> Result<QueryPage, ServeError> {
    if cap.is_expired(now) {
        return Err(ServeError::Expired);
    }
    if query.digest() != cap.query_digest {
        return Err(ServeError::DigestMismatch);
    }
    if snapshot.graph_frontier(&cap.graph) != cap.frontier_pin {
        return Err(ServeError::FrontierMismatch);
    }
    let authority = cap.policy();
    let policy = context.policy(&authority);
    Ok(run(query, snapshot, &policy, profile)?)
}

/// Serve a read under a path cap: check the cap against the
/// presented query, snapshot, and instant, then run the engine
/// under the cap's read policy.
///
/// The checks are ordered so a refusal never reaches the engine: an
/// expired cap, a query whose digest is not in the cap's set, and a
/// snapshot at a frontier other than the pin are each refused before
/// [`run`] is called. Under the cap's policy the engine itself
/// refuses any pattern naming another graph, exactly as for
/// [`serve`].
///
/// # Errors
///
/// [`ServeError`] for an expired cap, a digest outside the set
/// ([`ServeError::DigestNotInSet`]), a frontier mismatch, or the
/// engine's own refusal of the read.
pub fn serve_path(
    cap: &QueryPathCap,
    query: &Query,
    snapshot: &Snapshot,
    profile: &Profile,
    now: u64,
) -> Result<QueryPage, ServeError> {
    if cap.is_expired(now) {
        return Err(ServeError::Expired);
    }
    if !cap.names(query) {
        return Err(ServeError::DigestNotInSet);
    }
    if snapshot.graph_frontier(&cap.graph) != cap.frontier_pin {
        return Err(ServeError::FrontierMismatch);
    }
    Ok(run(query, snapshot, &cap.policy(), profile)?)
}

/// Serve a read under a path cap and server-resolved graph classifications.
///
/// The cap remains the graph authority; `context` can only narrow that
/// authority by applying its classification, clearance, and origin rules.
/// Expiry, membership, and frontier checks run before the evaluator, as in
/// [`serve_path`].
///
/// # Errors
///
/// [`ServeError`] for an expired cap, a digest outside the set, a frontier
/// mismatch, or the engine's own refusal of the read.
pub fn serve_path_classified(
    cap: &QueryPathCap,
    query: &Query,
    snapshot: &Snapshot,
    profile: &Profile,
    now: u64,
    context: &ClassifiedQueryContext<'_>,
) -> Result<QueryPage, ServeError> {
    if cap.is_expired(now) {
        return Err(ServeError::Expired);
    }
    if !cap.names(query) {
        return Err(ServeError::DigestNotInSet);
    }
    if snapshot.graph_frontier(&cap.graph) != cap.frontier_pin {
        return Err(ServeError::FrontierMismatch);
    }
    let authority = cap.policy();
    let policy = context.policy(&authority);
    Ok(run(query, snapshot, &policy, profile)?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::HashMap;

    use id_core::graph::query::{StoredAssertion, TermPattern, TriplePattern, Variable};
    use id_core::graph::term::{Term, Triple};
    use id_core::id_shape::{ContentId, HashProfile};
    use id_core::signed_envelope::EnvelopeId;

    use crate::query_policy::{QueryOrigin, QuerySensitivity};

    use super::*;

    fn graph(n: u8) -> LogicalGraphId {
        LogicalGraphId::new([n; 32])
    }

    fn record(n: u8) -> EnvelopeId {
        EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
    }

    fn term(tag: u8, byte: u8) -> Term {
        Term::typed(u64::from(tag), vec![byte])
    }

    fn assertion(graph_id: u8, record_id: u8) -> StoredAssertion {
        StoredAssertion {
            record: record(record_id),
            index: 0,
            graph: graph(graph_id),
            triple: Triple::new(term(1, 10), term(2, 20), term(3, 30)),
            source_record: None,
        }
    }

    fn var(name: &str) -> Variable {
        Variable::new(name).unwrap()
    }

    /// A query projecting `s` over every assertion in `graph_id`.
    fn query_for(graph_id: u8) -> Query {
        Query {
            patterns: vec![TriplePattern {
                graph: Some(graph(graph_id)),
                subject: Some(TermPattern::Var(var("s"))),
                predicate: None,
                object: None,
            }],
            projection: vec![var("s")],
            limit: None,
            cursor: None,
        }
    }

    fn snapshot() -> Snapshot {
        Snapshot::new(vec![assertion(7, 1), assertion(8, 2)])
    }

    fn cap_for(snapshot: &Snapshot, query: &Query, expires_at: u64) -> QueryCap {
        QueryCap::issue_for_snapshot(graph(7), query, snapshot, expires_at)
    }

    #[test]
    fn serves_exactly_the_named_query_and_graph() {
        let snapshot = snapshot();
        let query = query_for(7);
        let cap = cap_for(&snapshot, &query, 1_000);
        let page = serve(&cap, &query, &snapshot, &Profile::INITIAL, 500).unwrap();
        // The snapshot also holds an assertion in graph 8; the cap's
        // policy never visits it, so exactly one row comes back.
        assert_eq!(page.rows.len(), 1);
        assert!(page.complete);
    }

    #[test]
    fn budgeted_serve_charges_the_cap_and_journals_exhaustion() {
        let snapshot = snapshot();
        let query = query_for(7);
        let cap = cap_for(&snapshot, &query, 1_000);
        let budget = QueryBudget {
            max_scanned: 1_000,
            max_rows: 100,
            max_pages: 1,
            max_elapsed_ms: 1_000,
        };
        let mut session = budget_session(&cap, budget);
        let mut journal = ExhaustionJournal::new();
        let mut clock = || 0_u64;
        let page = serve_budgeted(
            &cap,
            &query,
            &snapshot,
            &Profile::INITIAL,
            500,
            &mut session,
            &mut clock,
            &mut journal,
        )
        .unwrap();
        assert_eq!(page.rows.len(), 1);

        let Err(BudgetedServeError::Budget(BudgetedError::Exhausted(record))) = serve_budgeted(
            &cap,
            &query,
            &snapshot,
            &Profile::INITIAL,
            500,
            &mut session,
            &mut clock,
            &mut journal,
        ) else {
            panic!("a one-page budget refuses the second page");
        };
        assert_eq!(record.capability, cap.id());
        assert_eq!(record.query, query.digest());
        assert_eq!(journal.appended(), 1);

        // Cap checks come first: an expired cap is refused without touching
        // the budget or the journal.
        let mut fresh = budget_session(&cap, budget);
        assert_eq!(
            serve_budgeted(
                &cap,
                &query,
                &snapshot,
                &Profile::INITIAL,
                1_000,
                &mut fresh,
                &mut clock,
                &mut journal,
            ),
            Err(BudgetedServeError::Cap(ServeError::Expired))
        );
        assert_eq!(journal.appended(), 1);
        assert_ne!(cap.id(), cap.attenuate(900).unwrap().id());
    }

    #[test]
    fn classified_serve_composes_clearance_with_cap_authority() {
        let snapshot = snapshot();
        let query = query_for(7);
        let cap = cap_for(&snapshot, &query, 1_000);
        let classifications = HashMap::from([
            (graph(7), QuerySensitivity::S1),
            (graph(8), QuerySensitivity::S0),
        ]);
        let allowed =
            ClassifiedQueryContext::new(&classifications, QuerySensitivity::S1, QueryOrigin::Local);

        let page =
            serve_classified(&cap, &query, &snapshot, &Profile::INITIAL, 500, &allowed).unwrap();
        // The cap grants graph 7 only; public graph 8 remains outside its
        // authority even though it is classified below the caller's clearance.
        assert_eq!(page.rows.len(), 1);
        assert!(page.complete);

        let unclassified = HashMap::new();
        let denied =
            ClassifiedQueryContext::new(&unclassified, QuerySensitivity::S1, QueryOrigin::Local);
        let page =
            serve_classified(&cap, &query, &snapshot, &Profile::INITIAL, 500, &denied).unwrap();
        // Missing classifications default to S2, so the cap's graph is hidden
        // from an S1 caller under low disclosure.
        assert!(page.rows.is_empty());
        assert!(page.complete);
    }

    #[test]
    fn classified_path_serve_applies_the_same_clearance() {
        let snapshot = snapshot();
        let query = query_named(7, "s");
        let cap = path_cap_for(&snapshot, std::slice::from_ref(&query), 1_000);
        let classifications = HashMap::from([(graph(7), QuerySensitivity::S2)]);
        let denied =
            ClassifiedQueryContext::new(&classifications, QuerySensitivity::S1, QueryOrigin::Local);

        let page = serve_path_classified(&cap, &query, &snapshot, &Profile::INITIAL, 500, &denied)
            .unwrap();
        assert!(page.rows.is_empty());
        assert!(page.complete);
    }

    #[test]
    fn classified_serving_keeps_cap_refusal_precedence() {
        let snapshot = snapshot();
        let query = query_for(7);
        let mut cap = cap_for(&snapshot, &query, 1_000);
        let classifications = HashMap::new();
        let context =
            ClassifiedQueryContext::new(&classifications, QuerySensitivity::S3, QueryOrigin::Local);

        assert_eq!(
            serve_classified(&cap, &query, &snapshot, &Profile::INITIAL, 1_000, &context)
                .unwrap_err(),
            ServeError::Expired
        );
        assert_eq!(
            serve_classified(
                &cap,
                &query_for(8),
                &snapshot,
                &Profile::INITIAL,
                500,
                &context,
            )
            .unwrap_err(),
            ServeError::DigestMismatch
        );

        cap.frontier_pin = Frontier([9; 32]);
        assert_eq!(
            serve_classified(&cap, &query, &snapshot, &Profile::INITIAL, 500, &context)
                .unwrap_err(),
            ServeError::FrontierMismatch
        );

        let mut path = path_cap_for(&snapshot, std::slice::from_ref(&query), 1_000);
        path.frontier_pin = Frontier([9; 32]);
        // Membership refusal precedes a wrong frontier, just as in `serve_path`.
        assert_eq!(
            serve_path_classified(
                &path,
                &query_for(8),
                &snapshot,
                &Profile::INITIAL,
                500,
                &context,
            )
            .unwrap_err(),
            ServeError::DigestNotInSet
        );
        assert_eq!(
            serve_path_classified(&path, &query, &snapshot, &Profile::INITIAL, 500, &context,)
                .unwrap_err(),
            ServeError::FrontierMismatch
        );
    }

    #[test]
    fn expired_cap_serves_nothing() {
        let snapshot = snapshot();
        let query = query_for(7);
        let cap = cap_for(&snapshot, &query, 1_000);
        // At the expiry instant the cap is already dead.
        let error = serve(&cap, &query, &snapshot, &Profile::INITIAL, 1_000).unwrap_err();
        assert_eq!(error, ServeError::Expired);
        assert_eq!(error.class(), "cap_expired");
    }

    #[test]
    fn another_query_is_refused_by_digest() {
        let snapshot = snapshot();
        let cap = cap_for(&snapshot, &query_for(7), 1_000);
        let other = query_for(8);
        let error = serve(&cap, &other, &snapshot, &Profile::INITIAL, 500).unwrap_err();
        assert_eq!(error, ServeError::DigestMismatch);
    }

    #[test]
    fn another_snapshot_is_refused_by_frontier_pin() {
        let snapshot = snapshot();
        let query = query_for(7);
        let mut cap = cap_for(&snapshot, &query, 1_000);
        cap.frontier_pin = Frontier([9; 32]);
        let error = serve(&cap, &query, &snapshot, &Profile::INITIAL, 500).unwrap_err();
        assert_eq!(error, ServeError::FrontierMismatch);
    }

    #[test]
    fn attenuation_may_only_narrow_the_expiry() {
        let snapshot = snapshot();
        let query = query_for(7);
        let cap = cap_for(&snapshot, &query, 1_000);

        let narrowed = cap.attenuate(600).unwrap();
        assert_eq!(narrowed.expires_at, 600);
        assert_eq!(narrowed.graph, cap.graph);
        assert_eq!(narrowed.query_digest, cap.query_digest);
        assert_eq!(narrowed.frontier_pin, cap.frontier_pin);

        // The narrowed copy dies at 600 where the original still serves.
        assert!(serve(&narrowed, &query, &snapshot, &Profile::INITIAL, 600).is_err());
        assert!(serve(&cap, &query, &snapshot, &Profile::INITIAL, 600).is_ok());

        // A later expiry is not an attenuation.
        assert_eq!(
            cap.attenuate(1_001).unwrap_err(),
            AttenuateError::LaterExpiry {
                cap_expires_at: 1_000,
                requested: 1_001,
            }
        );
    }

    /// A query over `graph_id` projecting a caller-named variable:
    /// distinct variables give distinct digests over the same graph.
    fn query_named(graph_id: u8, name: &str) -> Query {
        Query {
            patterns: vec![TriplePattern {
                graph: Some(graph(graph_id)),
                subject: Some(TermPattern::Var(var(name))),
                predicate: None,
                object: None,
            }],
            projection: vec![var(name)],
            limit: None,
            cursor: None,
        }
    }

    fn path_cap_for(snapshot: &Snapshot, queries: &[Query], expires_at: u64) -> QueryPathCap {
        QueryPathCap::issue_for_snapshot(graph(7), queries, snapshot, expires_at).unwrap()
    }

    #[test]
    fn path_cap_serves_exactly_its_named_queries() {
        let snapshot = snapshot();
        let one = query_named(7, "s");
        let two = query_named(7, "t");
        let cap = path_cap_for(&snapshot, &[one.clone(), two.clone()], 1_000);
        for query in [&one, &two] {
            let page = serve_path(&cap, query, &snapshot, &Profile::INITIAL, 500).unwrap();
            assert_eq!(page.rows.len(), 1);
            assert!(page.complete);
        }
        // A third declared query over the *same* graph is refused by
        // membership, not by the engine: its digest is not in the set.
        let third = query_named(7, "u");
        let error = serve_path(&cap, &third, &snapshot, &Profile::INITIAL, 500).unwrap_err();
        assert_eq!(error, ServeError::DigestNotInSet);
        assert_eq!(error.class(), "cap_digest_not_in_set");
    }

    #[test]
    fn empty_path_set_issuance_is_refused() {
        let snapshot = snapshot();
        assert_eq!(
            QueryPathCap::issue_for_snapshot(graph(7), &[], &snapshot, 1_000).unwrap_err(),
            PathIssueError::EmptyPathSet
        );
    }

    #[test]
    fn path_attenuation_serves_strictly_less() {
        let snapshot = snapshot();
        let one = query_named(7, "s");
        let two = query_named(7, "t");
        let cap = path_cap_for(&snapshot, &[one.clone(), two.clone()], 1_000);
        let narrowed = cap.attenuate(&[one.digest()], 600).unwrap();
        assert_eq!(narrowed.query_digests, BTreeSet::from([one.digest()]));
        assert_eq!(narrowed.graph, cap.graph);
        assert_eq!(narrowed.frontier_pin, cap.frontier_pin);
        // The kept query still serves inside the narrowed window…
        assert!(serve_path(&narrowed, &one, &snapshot, &Profile::INITIAL, 500).is_ok());
        // …the dropped query is refused by membership…
        assert_eq!(
            serve_path(&narrowed, &two, &snapshot, &Profile::INITIAL, 500).unwrap_err(),
            ServeError::DigestNotInSet
        );
        // …and the earlier expiry binds where the original still serves.
        assert_eq!(
            serve_path(&narrowed, &one, &snapshot, &Profile::INITIAL, 600).unwrap_err(),
            ServeError::Expired
        );
        assert!(serve_path(&cap, &one, &snapshot, &Profile::INITIAL, 600).is_ok());
    }

    #[test]
    fn widening_path_attenuations_are_refused() {
        let snapshot = snapshot();
        let one = query_named(7, "s");
        let cap = path_cap_for(&snapshot, &[one.clone()], 1_000);
        // A foreign digest widens the set.
        let foreign = query_named(7, "t").digest();
        assert_eq!(
            cap.attenuate(&[foreign], 500).unwrap_err(),
            PathAttenuateError::NotInSet { digest: foreign }
        );
        // An empty keep names no read at all.
        assert_eq!(
            cap.attenuate(&[], 500).unwrap_err(),
            PathAttenuateError::EmptySubset
        );
        // A later expiry widens the term.
        assert_eq!(
            cap.attenuate(&[one.digest()], 1_001).unwrap_err(),
            PathAttenuateError::LaterExpiry {
                cap_expires_at: 1_000,
                requested: 1_001,
            }
        );
    }

    #[test]
    fn path_checks_fire_before_the_engine() {
        let snapshot = snapshot();
        let one = query_named(7, "s");
        let cap = path_cap_for(&snapshot, &[one.clone()], 1_000);
        // A snapshot at another frontier, built by pinning the cap
        // elsewhere: every refusal below must precede the engine.
        let mut wrong_frontier = cap.clone();
        wrong_frontier.frontier_pin = Frontier([9; 32]);
        // Expired beats frontier.
        assert_eq!(
            serve_path(&wrong_frontier, &one, &snapshot, &Profile::INITIAL, 1_000).unwrap_err(),
            ServeError::Expired
        );
        // Membership beats frontier.
        let outsider = query_named(7, "t");
        assert_eq!(
            serve_path(
                &wrong_frontier,
                &outsider,
                &snapshot,
                &Profile::INITIAL,
                500
            )
            .unwrap_err(),
            ServeError::DigestNotInSet
        );
        // Frontier is checked last of the three.
        assert_eq!(
            serve_path(&wrong_frontier, &one, &snapshot, &Profile::INITIAL, 500).unwrap_err(),
            ServeError::FrontierMismatch
        );
        // And an expired cap refuses even a query the engine itself
        // would refuse (it names graph 8 under a graph-7 cap): the
        // engine is never reached, so the answer is Expired, not a
        // Query error.
        let engine_refused = query_for(8);
        let expired = path_cap_for(&snapshot, &[engine_refused.clone()], 1_000);
        assert_eq!(
            serve_path(
                &expired,
                &engine_refused,
                &snapshot,
                &Profile::INITIAL,
                1_000
            )
            .unwrap_err(),
            ServeError::Expired
        );
    }

    #[test]
    fn from_cap_serves_its_one_query() {
        let snapshot = snapshot();
        let query = query_for(7);
        let single = cap_for(&snapshot, &query, 1_000);
        let path = QueryPathCap::from_cap(&single);
        assert_eq!(path.graph, single.graph);
        assert_eq!(path.frontier_pin, single.frontier_pin);
        assert_eq!(path.expires_at, single.expires_at);
        assert_eq!(path.query_digests, BTreeSet::from([query.digest()]));
        let page = serve_path(&path, &query, &snapshot, &Profile::INITIAL, 500).unwrap();
        assert_eq!(page.rows.len(), 1);
        let other = query_named(7, "t");
        assert_eq!(
            serve_path(&path, &other, &snapshot, &Profile::INITIAL, 500).unwrap_err(),
            ServeError::DigestNotInSet
        );
    }

    #[test]
    fn policy_reads_only_the_cap_graph() {
        let snapshot = snapshot();
        let query = query_for(7);
        let cap = cap_for(&snapshot, &query, 1_000);
        let policy = cap.policy();
        assert!(policy.may_read(&graph(7)));
        assert!(!policy.may_read(&graph(8)));
    }
}
