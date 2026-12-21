//! Query capabilities with a freshness ceiling: the ceiling form of
//! the query cap (#18873, IDEA-0500; the follow-up slice 1's landed
//! note named as remaining work).
//!
//! Slice 1's [`crate::query_cap::QueryCap`] pins the exact snapshot
//! frontier it was issued at, because the frontier the query path
//! reports — `id_core::graph::cursor::Frontier`, a hash of the
//! snapshot's assertion ids — carries no freshness order. The
//! partial-order frontier of `id_core::freshness` does carry one, but
//! the query path never produces or consumes it: a
//! [`Snapshot`](id_core::graph::query::Snapshot) exposes only its
//! hash frontier, so no snapshot → freshness-frontier mapping can be
//! derived inside this crate.
//!
//! This module therefore takes the mapping where it exists: at the
//! serve boundary. A [`CeilingQueryCap`] names one graph, one query
//! by digest, a **freshness ceiling** (an
//! [`id_core::freshness::Frontier`]), and an expiry. The layer that
//! built the snapshot — the store or view layer that knows the
//! snapshot's per-input marks — supplies the snapshot's freshness
//! frontier alongside it, exactly as
//! `id_core::freshness::check_freshness` takes the server's current
//! frontier as an input. [`serve_within_ceiling`] serves the read
//! only when that frontier compares at or below the cap's ceiling;
//! a snapshot fresher than the ceiling, or one whose frontier is
//! incomparable with it (different input set, diverged history), is
//! refused before the engine runs.
//!
//! Attenuation narrows on both axes: an attenuated copy may carry an
//! earlier expiry and/or a lower ceiling, never a later expiry or a
//! higher (or incomparable) ceiling. Expiry uses the crate's existing
//! idiom: unix seconds as `u64`, and a cap is expired at or after its
//! `expires_at` instant (the same rule `query_cap` applies).

use std::cmp::Ordering;
use std::fmt;

use id_core::freshness::Frontier as FreshnessFrontier;
use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, QueryError, QueryPage, Snapshot, run,
};
use id_core::signed_envelope::LogicalGraphId;

/// An attenuable reference naming one graph read under a freshness
/// ceiling: one logical graph, one declared query by digest, the
/// freshest snapshot freshness frontier it may serve, and an expiry
/// instant (unix seconds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CeilingQueryCap {
    /// The one logical graph the read may touch.
    pub graph: LogicalGraphId,
    /// The digest of the one declared query the cap serves
    /// ([`Query::digest`]).
    pub query_digest: [u8; 32],
    /// The freshness ceiling: a snapshot whose freshness frontier
    /// compares above this frontier, or incomparable with it, is
    /// refused.
    pub ceiling: FreshnessFrontier,
    /// Expiry instant, unix seconds. At or after this instant the cap
    /// serves nothing.
    pub expires_at: u64,
}

impl CeilingQueryCap {
    /// Issue a cap for `query` against the graph it is served from,
    /// with freshness ceiling `ceiling`, expiring at `expires_at`
    /// (unix seconds). The query digest is taken from the query
    /// itself, so a cap can never name a query other than the one
    /// presented at issuance.
    #[must_use]
    pub fn issue(
        graph: LogicalGraphId,
        query: &Query,
        ceiling: FreshnessFrontier,
        expires_at: u64,
    ) -> Self {
        Self {
            graph,
            query_digest: query.digest(),
            ceiling,
            expires_at,
        }
    }

    /// Whether the cap has expired at `now` (unix seconds): at or
    /// after the expiry instant it serves nothing.
    #[must_use]
    pub const fn is_expired(&self, now: u64) -> bool {
        now >= self.expires_at
    }

    /// Seconds remaining until expiry at `now` (unix seconds), or `0` when
    /// already expired.
    #[must_use]
    pub const fn remaining_ttl_secs(&self, now: u64) -> u64 {
        self.expires_at.saturating_sub(now)
    }

    /// Whether `query` matches the query digest pinned by this cap.
    #[must_use]
    pub fn matches_query(&self, query: &Query) -> bool {
        query.digest() == self.query_digest
    }

    /// Whether a snapshot at freshness frontier `frontier` is within
    /// this cap's ceiling: comparable with it and at or below it.
    #[must_use]
    pub fn admits(&self, frontier: &FreshnessFrontier) -> bool {
        matches!(
            frontier.compare(&self.ceiling),
            Some(Ordering::Less | Ordering::Equal)
        )
    }

    /// An attenuated copy of this cap expiring at `expires_at` with
    /// freshness ceiling `ceiling`. The graph and query digest are
    /// identical by construction; the expiry may only move earlier
    /// and the ceiling may only move lower (or stay equal).
    ///
    /// # Errors
    ///
    /// [`CeilingAttenuateError::LaterExpiry`] when `expires_at` is
    /// later than this cap's own expiry;
    /// [`CeilingAttenuateError::RaisedCeiling`] when `ceiling`
    /// compares above this cap's ceiling;
    /// [`CeilingAttenuateError::IncomparableCeiling`] when the two
    /// ceilings cannot be compared at all.
    pub fn attenuate(
        &self,
        expires_at: u64,
        ceiling: FreshnessFrontier,
    ) -> Result<Self, CeilingAttenuateError> {
        if expires_at > self.expires_at {
            return Err(CeilingAttenuateError::LaterExpiry {
                cap_expires_at: self.expires_at,
                requested: expires_at,
            });
        }
        match ceiling.compare(&self.ceiling) {
            Some(Ordering::Less | Ordering::Equal) => Ok(Self {
                graph: self.graph,
                query_digest: self.query_digest,
                ceiling,
                expires_at,
            }),
            Some(Ordering::Greater) => Err(CeilingAttenuateError::RaisedCeiling),
            None => Err(CeilingAttenuateError::IncomparableCeiling),
        }
    }

    /// The read policy this cap presents to the engine: it may read
    /// the cap's one graph, and no other.
    fn policy(&self) -> CeilingReadPolicy {
        CeilingReadPolicy { graph: self.graph }
    }
}

/// Why an attenuation of a [`CeilingQueryCap`] was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CeilingAttenuateError {
    /// An attenuated copy may not outlive the cap it derives from.
    LaterExpiry {
        /// The expiry of the cap being attenuated.
        cap_expires_at: u64,
        /// The later expiry that was requested.
        requested: u64,
    },
    /// An attenuated copy's ceiling may not exceed the original's.
    RaisedCeiling,
    /// The requested ceiling cannot be compared with the original's,
    /// so it cannot be shown to narrow it.
    IncomparableCeiling,
}

impl CeilingAttenuateError {
    /// A stable refusal code for structured logs and telemetry.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::LaterExpiry { .. } => "cap_later_expiry",
            Self::RaisedCeiling => "cap_raised_ceiling",
            Self::IncomparableCeiling => "cap_incomparable_ceiling",
        }
    }
}

impl fmt::Display for CeilingAttenuateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LaterExpiry {
                cap_expires_at,
                requested,
            } => write!(
                f,
                "attenuated cap expires at {requested}, after the original cap's {cap_expires_at}"
            ),
            Self::RaisedCeiling => {
                write!(f, "attenuated cap's ceiling exceeds the original cap's")
            }
            Self::IncomparableCeiling => write!(
                f,
                "attenuated cap's ceiling is incomparable with the original cap's"
            ),
        }
    }
}

impl std::error::Error for CeilingAttenuateError {}

/// Domain separation tag for [`CeilingReadPolicy::authority_generation`],
/// distinct from `QueryCap`'s tag so cursors cannot be replayed across cap
/// types or across distinct logical graphs.
const CEILING_GRAPH_GENERATION_DOMAIN: &[u8] = b"id/query-ceiling-graph-gen/v1\0";

/// The engine read policy derived from a [`CeilingQueryCap`]: exactly
/// the cap's graph is readable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CeilingReadPolicy {
    graph: LogicalGraphId,
}

impl GraphReadPolicy for CeilingReadPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        *graph == self.graph
    }

    fn authority_generation(&self) -> u64 {
        use sha2::{Digest as _, Sha256};

        let mut hasher = Sha256::new();
        hasher.update(CEILING_GRAPH_GENERATION_DOMAIN);
        hasher.update(self.graph.as_bytes());
        let digest = hasher.finalize();
        u64::from_be_bytes([
            digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
        ])
    }
}

/// Why a ceiling-cap serve was refused, or the engine error it
/// surfaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CeilingServeError {
    /// The cap had expired at the serve instant.
    Expired,
    /// The presented query is not the query the cap names.
    DigestMismatch,
    /// The snapshot's freshness frontier is above the cap's ceiling.
    AboveCeiling,
    /// The snapshot's freshness frontier cannot be compared with the
    /// cap's ceiling (different input set or diverged history).
    IncomparableFrontier,
    /// The engine refused or failed the read under the cap's policy.
    Query(QueryError),
}

impl CeilingServeError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Expired => "cap_expired",
            Self::DigestMismatch => "cap_digest_mismatch",
            Self::AboveCeiling => "cap_above_freshness_ceiling",
            Self::IncomparableFrontier => "cap_frontier_incomparable",
            Self::Query(error) => error.class(),
        }
    }

    /// Whether this refusal happened at the pre-engine capability boundary
    /// rather than inside the query engine.
    #[must_use]
    pub const fn is_cap_refusal(&self) -> bool {
        !matches!(self, Self::Query(_))
    }

    /// Whether this refusal was caused by a freshness-ceiling violation
    /// (`AboveCeiling` or `IncomparableFrontier`).
    #[must_use]
    pub const fn is_frontier_refusal(&self) -> bool {
        matches!(self, Self::AboveCeiling | Self::IncomparableFrontier)
    }
}

impl fmt::Display for CeilingServeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Expired => write!(f, "query cap has expired"),
            Self::DigestMismatch => {
                write!(f, "query is not the query the cap names")
            }
            Self::AboveCeiling => {
                write!(f, "snapshot is fresher than the cap's ceiling")
            }
            Self::IncomparableFrontier => write!(
                f,
                "snapshot freshness frontier is incomparable with the cap's ceiling"
            ),
            Self::Query(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for CeilingServeError {}

impl From<QueryError> for CeilingServeError {
    fn from(error: QueryError) -> Self {
        Self::Query(error)
    }
}

/// Serve the read `cap` names, under its freshness ceiling: check the
/// cap against the presented query, instant, and the snapshot's
/// freshness frontier, then run the engine under the cap's read
/// policy.
///
/// `snapshot_frontier` is the freshness frontier of `snapshot`,
/// supplied by the layer that built the snapshot — the query path
/// itself reports only the snapshot's hash frontier, from which no
/// freshness frontier can be derived (see the module docs).
///
/// The checks are ordered so a refusal never reaches the engine: an
/// expired cap, a query whose digest differs from the cap's, a
/// snapshot above the ceiling, and a snapshot whose frontier is
/// incomparable with the ceiling are each refused before [`run`] is
/// called. Under the cap's policy the engine itself refuses any
/// pattern naming another graph with
/// [`QueryError::UnauthorizedGraph`], and assertions outside the
/// cap's graph are never visited.
///
/// # Errors
///
/// [`CeilingServeError`] for an expired cap, a digest mismatch, an
/// above-ceiling or incomparable snapshot frontier, or the engine's
/// own refusal of the read.
pub fn serve_within_ceiling(
    cap: &CeilingQueryCap,
    query: &Query,
    snapshot: &Snapshot,
    snapshot_frontier: &FreshnessFrontier,
    profile: &Profile,
    now: u64,
) -> Result<QueryPage, CeilingServeError> {
    if cap.is_expired(now) {
        return Err(CeilingServeError::Expired);
    }
    if query.digest() != cap.query_digest {
        return Err(CeilingServeError::DigestMismatch);
    }
    match snapshot_frontier.compare(&cap.ceiling) {
        Some(Ordering::Less | Ordering::Equal) => {}
        Some(Ordering::Greater) => return Err(CeilingServeError::AboveCeiling),
        None => return Err(CeilingServeError::IncomparableFrontier),
    }
    Ok(run(query, snapshot, &cap.policy(), profile)?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use id_core::freshness::{InputFrontier, InputId};
    use id_core::graph::query::{StoredAssertion, TermPattern, TriplePattern, Variable};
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

    /// A one-input freshness frontier: the `feed` list input at
    /// head sequence `head_seq`.
    fn frontier_at(head_seq: u64) -> FreshnessFrontier {
        FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(head_seq, 0))])
    }

    fn cap_with_ceiling(head_seq: u64, expires_at: u64) -> CeilingQueryCap {
        CeilingQueryCap::issue(graph(7), &query_for(7), frontier_at(head_seq), expires_at)
    }

    #[test]
    fn serves_at_and_below_the_ceiling() {
        let snapshot = snapshot();
        let query = query_for(7);
        let cap = cap_with_ceiling(10, 1_000);

        // Below the ceiling: the snapshot at head 7 is admitted, and
        // only the cap's graph is read (the graph-8 assertion in the
        // snapshot is never visited).
        let page = serve_within_ceiling(
            &cap,
            &query,
            &snapshot,
            &frontier_at(7),
            &Profile::INITIAL,
            500,
        )
        .unwrap();
        assert_eq!(page.rows.len(), 1);
        assert!(page.complete);

        // Exactly at the ceiling: still admitted.
        assert!(
            serve_within_ceiling(
                &cap,
                &query,
                &snapshot,
                &frontier_at(10),
                &Profile::INITIAL,
                500
            )
            .is_ok()
        );
    }

    #[test]
    fn above_the_ceiling_is_refused() {
        let snapshot = snapshot();
        let query = query_for(7);
        let cap = cap_with_ceiling(10, 1_000);
        let error = serve_within_ceiling(
            &cap,
            &query,
            &snapshot,
            &frontier_at(11),
            &Profile::INITIAL,
            500,
        )
        .unwrap_err();
        assert_eq!(error, CeilingServeError::AboveCeiling);
        assert_eq!(error.class(), "cap_above_freshness_ceiling");
    }

    #[test]
    fn incomparable_frontier_is_refused() {
        let snapshot = snapshot();
        let query = query_for(7);
        let cap = cap_with_ceiling(10, 1_000);
        // A frontier over a different input set cannot be compared
        // with the ceiling, so it cannot be shown to be within it.
        let foreign =
            FreshnessFrontier::from_inputs([(InputId::new("other"), InputFrontier::relation(3))]);
        let error = serve_within_ceiling(&cap, &query, &snapshot, &foreign, &Profile::INITIAL, 500)
            .unwrap_err();
        assert_eq!(error, CeilingServeError::IncomparableFrontier);
        assert_eq!(error.class(), "cap_frontier_incomparable");
    }

    #[test]
    fn expired_cap_and_wrong_query_are_refused_first() {
        let snapshot = snapshot();
        let query = query_for(7);
        let cap = cap_with_ceiling(10, 1_000);

        let error = serve_within_ceiling(
            &cap,
            &query,
            &snapshot,
            &frontier_at(7),
            &Profile::INITIAL,
            1_000,
        )
        .unwrap_err();
        assert_eq!(error, CeilingServeError::Expired);

        let error = serve_within_ceiling(
            &cap,
            &query_for(8),
            &snapshot,
            &frontier_at(7),
            &Profile::INITIAL,
            500,
        )
        .unwrap_err();
        assert_eq!(error, CeilingServeError::DigestMismatch);
    }

    #[test]
    fn attenuation_may_only_narrow_expiry_and_ceiling() {
        let cap = cap_with_ceiling(10, 1_000);

        let narrowed = cap.attenuate(600, frontier_at(4)).unwrap();
        assert_eq!(narrowed.expires_at, 600);
        assert!(narrowed.admits(&frontier_at(4)));
        assert!(!narrowed.admits(&frontier_at(5)));
        assert_eq!(narrowed.graph, cap.graph);
        assert_eq!(narrowed.query_digest, cap.query_digest);

        // The narrowed copy refuses a snapshot the original admits.
        let snapshot = snapshot();
        let query = query_for(7);
        assert!(
            serve_within_ceiling(
                &narrowed,
                &query,
                &snapshot,
                &frontier_at(7),
                &Profile::INITIAL,
                500
            )
            .is_err()
        );
        assert!(
            serve_within_ceiling(
                &cap,
                &query,
                &snapshot,
                &frontier_at(7),
                &Profile::INITIAL,
                500
            )
            .is_ok()
        );

        // A later expiry is not an attenuation.
        assert_eq!(
            cap.attenuate(1_001, frontier_at(4)).unwrap_err(),
            CeilingAttenuateError::LaterExpiry {
                cap_expires_at: 1_000,
                requested: 1_001,
            }
        );

        // A higher ceiling is not an attenuation.
        assert_eq!(
            cap.attenuate(600, frontier_at(11)).unwrap_err(),
            CeilingAttenuateError::RaisedCeiling
        );

        // An incomparable ceiling cannot be shown to narrow.
        let foreign =
            FreshnessFrontier::from_inputs([(InputId::new("other"), InputFrontier::relation(3))]);
        assert_eq!(
            cap.attenuate(600, foreign).unwrap_err(),
            CeilingAttenuateError::IncomparableCeiling
        );
    }

    #[test]
    fn policy_reads_only_the_cap_graph() {
        let cap = cap_with_ceiling(10, 1_000);
        let policy = cap.policy();
        assert!(policy.may_read(&graph(7)));
        assert!(!policy.may_read(&graph(8)));
    }

    #[test]
    fn ttl_query_match_and_error_diagnostic_helpers() {
        let cap = cap_with_ceiling(10, 1_000);
        assert_eq!(cap.remaining_ttl_secs(250), 750);
        assert_eq!(cap.remaining_ttl_secs(1_000), 0);
        assert_eq!(cap.remaining_ttl_secs(1_500), 0);
        assert!(cap.matches_query(&query_for(7)));
        assert!(!cap.matches_query(&query_for(8)));

        assert!(CeilingServeError::Expired.is_cap_refusal());
        assert!(!CeilingServeError::Expired.is_frontier_refusal());
        assert!(CeilingServeError::AboveCeiling.is_frontier_refusal());
        assert!(CeilingServeError::IncomparableFrontier.is_frontier_refusal());

        assert_eq!(
            CeilingAttenuateError::LaterExpiry {
                cap_expires_at: 10,
                requested: 20,
            }
            .code(),
            "cap_later_expiry"
        );
        assert_eq!(
            CeilingAttenuateError::RaisedCeiling.code(),
            "cap_raised_ceiling"
        );
        assert_eq!(
            CeilingAttenuateError::IncomparableCeiling.code(),
            "cap_incomparable_ceiling"
        );
    }
}
