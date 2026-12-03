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
//! - **The frontier is a pin, not a ceiling.** The frontier a query
//!   page reports is `id_core::graph::cursor::Frontier`, a hash of the
//!   snapshot's assertions; its byte order carries no freshness
//!   meaning, so "serve anything up to this frontier" is not a
//!   checkable statement. A cap therefore pins the exact frontier it
//!   was issued at. (The partial-order frontier of
//!   `id_core::freshness` is a different type that the query path
//!   never produces or consumes.)
//! - **Attenuation narrows the expiry only.** The graph, the query
//!   digest, and the frontier pin are fixed at issuance; an attenuated
//!   copy may carry an earlier expiry, never a later one. Serving
//!   strictly less than the original is achieved by issuing a new cap
//!   for a narrower read, not by widening an existing one.
//!
//! Expiry uses the crate's existing idiom: unix seconds as `u64`, and
//! a cap is expired at or after its `expires_at` instant (the same
//! rule `agent_delegation` applies).

use std::fmt;

use id_core::graph::cursor::Frontier;
use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, QueryError, QueryPage, Snapshot, run,
};
use id_core::signed_envelope::LogicalGraphId;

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
    /// pinned to `frontier_pin`, expiring at `expires_at` (unix
    /// seconds). The query digest is taken from the query itself, so
    /// a cap can never name a query other than the one presented at
    /// issuance.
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

/// The engine read policy derived from a [`QueryCap`]: exactly the
/// cap's graph is readable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CapReadPolicy {
    graph: LogicalGraphId,
}

impl GraphReadPolicy for CapReadPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        *graph == self.graph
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
    if snapshot.frontier() != cap.frontier_pin {
        return Err(ServeError::FrontierMismatch);
    }
    Ok(run(query, snapshot, &cap.policy(), profile)?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use id_core::graph::query::{
        StoredAssertion, TermPattern, TriplePattern, Variable,
    };
    use id_core::graph::term::{Term, Triple};
    use id_core::id_shape::{ContentId, HashProfile};
    use id_core::signed_envelope::EnvelopeId;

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
        QueryCap::issue(graph(7), query, snapshot.frontier(), expires_at)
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
        assert!(
            serve(&narrowed, &query, &snapshot, &Profile::INITIAL, 600).is_err()
        );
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
