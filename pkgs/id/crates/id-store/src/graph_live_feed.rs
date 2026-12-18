//! Live query-feed adapter bridging [`GraphIndex`] incremental commits to [`LiveSubHost`],
//! [`SyncFeedDriver`], and [`HostSession`] (`M1a` / `M1d` store-to-wire boundary).
//!
//! Never materializes `Snapshot::stored_assertions()`: initial subscription baselines read
//! through [`GraphReadSession`] (`TriplePatternSource`) and index commits drive feeds
//! incrementally from `(IndexCommitResult::applied, IndexCommitResult::retracted)` deltas.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Bound;

use id_core::graph::accelerator::{MaskedMatrix, VisibilityScope};
use id_core::graph::cursor::Frontier;
use id_core::graph::live_query::{
    FeedError, FeedOutcome, GraphReadPolicySync, QueryFeed, SubQuerySpec, SyncFeedDriver,
    query_vis_key,
};
use id_core::graph::live_sub::{
    CausalWatermark, EndReason, HostConfig, LiveSubHost, SubError, SubId, VisKey,
};
use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, HostSession, Refusal};
use id_core::graph::query::{
    GraphReadPolicy, Profile, QueryError as CoreQueryError, Snapshot, StoredAssertion,
    TriplePatternSource,
};
use id_core::graph::term::{Term as CoreTerm, Triple as CoreTriple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

use crate::graph_index::{
    GraphIndex, IndexCommitResult, IndexError, IndexedTriple, Order, Pattern, ROW_CEILING, plan,
};

/// Opaque session identifier assigned by [`GraphIndexLiveAdapter`].
pub type SessionHandle = u64;

/// Authorized view parameters produced by [`LiveSubAuthorizer`].
pub struct AuthorizedSubscription {
    /// Capability scope hash isolating this subscriber cohort's [`VisKey`].
    pub scope: [u8; 32],
    /// Thread-safe read policy evaluated when seeding, refreshing, and fencing epochs.
    pub policy: Box<dyn GraphReadPolicySync>,
    /// Operator query execution profile (step budget, page/row ceilings).
    pub profile: Profile,
    /// Maximum rows allowed in the materialized live view.
    pub max_rows: usize,
}

impl fmt::Debug for AuthorizedSubscription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthorizedSubscription")
            .field("scope", &self.scope)
            .field("profile", &self.profile)
            .field("max_rows", &self.max_rows)
            .field("policy_generation", &self.policy.authority_generation())
            .finish()
    }
}

/// Capability verifier hook translating `(SubQuerySpec, cap_proof)` into an
/// [`AuthorizedSubscription`] (`None` fails closed as [`Refusal::Unavailable`]).
pub trait LiveSubAuthorizer: Send + Sync {
    /// Authorizes `spec` under `cap_proof`, returning `None` to deny subscription.
    fn authorize(&self, spec: &SubQuerySpec, cap_proof: &[u8]) -> Option<AuthorizedSubscription>;
}

/// Errors returned by [`GraphIndexLiveAdapter`] and [`IndexMaskedMatrix`].
#[derive(Debug)]
pub enum LiveFeedError {
    /// Underlying graph index error.
    Index(IndexError),
    /// Feed evaluation or row ceiling error.
    Feed(FeedError),
    /// Live subscription state machine error.
    Sub(SubError),
    /// Indexed triple bytes could not decode as canonical CBOR terms.
    InvalidTermEncoding,
    /// Referenced session handle is not open.
    UnknownSession(SessionHandle),
    /// Pre-masked matrix or policy epoch is stale and must be rebuilt.
    StaleMask,
}

impl LiveFeedError {
    /// Stable machine-readable error class matching `TEST_INFRA.md`.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Index(e) => e.class(),
            Self::Feed(e) => e.class(),
            Self::Sub(e) => e.class(),
            Self::InvalidTermEncoding => "invalid_term_encoding",
            Self::UnknownSession(_) => "unknown_session",
            Self::StaleMask => "stale_mask",
        }
    }
}

impl fmt::Display for LiveFeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Index(e) => e.fmt(f),
            Self::Feed(e) => e.fmt(f),
            Self::Sub(e) => e.fmt(f),
            Self::InvalidTermEncoding => f.write_str("indexed triple term failed CBOR decode"),
            Self::UnknownSession(id) => write!(f, "unknown live subscription session {id}"),
            Self::StaleMask => f.write_str("masked matrix or capability epoch is stale"),
        }
    }
}

impl std::error::Error for LiveFeedError {}

impl From<IndexError> for LiveFeedError {
    fn from(e: IndexError) -> Self {
        Self::Index(e)
    }
}

impl From<FeedError> for LiveFeedError {
    fn from(e: FeedError) -> Self {
        Self::Feed(e)
    }
}

impl From<SubError> for LiveFeedError {
    fn from(e: SubError) -> Self {
        Self::Sub(e)
    }
}

impl From<CoreQueryError> for LiveFeedError {
    fn from(e: CoreQueryError) -> Self {
        Self::Feed(FeedError::Query(e))
    }
}

/// Result of dispatching an index commit or policy refresh across all registered live feeds.
#[derive(Debug, Default)]
pub struct CommitDispatch {
    /// Per-feed refresh outcomes in driver registration order.
    pub outcomes: Vec<Result<FeedOutcome, FeedError>>,
    /// Outbound wire frames grouped by active session handle.
    pub frames: Vec<(SessionHandle, Vec<HostFrame>)>,
}

/// Thread-safe (`Send + Sync`) store-to-wire live subscription adapter combining [`LiveSubHost`],
/// [`SyncFeedDriver`], and per-connection [`HostSession`]s.
pub struct GraphIndexLiveAdapter {
    host: LiveSubHost,
    driver: SyncFeedDriver,
    sessions: BTreeMap<SessionHandle, HostSession>,
    next_session_id: SessionHandle,
    sub_owners: BTreeMap<SubId, (SessionHandle, VisKey)>,
    vis_subs: BTreeMap<VisKey, BTreeSet<SubId>>,
}

impl fmt::Debug for GraphIndexLiveAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphIndexLiveAdapter")
            .field("feed_count", &self.driver.feed_count())
            .field("session_count", &self.sessions.len())
            .field("sub_count", &self.sub_owners.len())
            .finish()
    }
}

impl GraphIndexLiveAdapter {
    /// Creates a new live adapter with `config`.
    #[must_use]
    pub fn new(config: HostConfig) -> Self {
        Self {
            host: LiveSubHost::new(config),
            driver: SyncFeedDriver::new(),
            sessions: BTreeMap::new(),
            next_session_id: 1,
            sub_owners: BTreeMap::new(),
            vis_subs: BTreeMap::new(),
        }
    }

    /// Read-only view of the underlying [`LiveSubHost`].
    #[must_use]
    pub const fn host(&self) -> &LiveSubHost {
        &self.host
    }

    /// Read-only view of the underlying [`SyncFeedDriver`].
    #[must_use]
    pub const fn driver(&self) -> &SyncFeedDriver {
        &self.driver
    }

    /// Returns the current [`CausalWatermark`] for `vis_key`.
    #[must_use]
    pub fn head(&self, vis_key: &VisKey) -> CausalWatermark {
        self.host.head(vis_key)
    }

    /// Opens a new client [`HostSession`] and returns its handle.
    pub fn open_session(&mut self) -> SessionHandle {
        let id = self.next_session_id;
        self.next_session_id = self.next_session_id.saturating_add(1);
        self.sessions.insert(id, HostSession::new());
        id
    }

    /// Closes `session_id`, cancelling and releasing every subscription it owns.
    pub fn close_session(&mut self, session_id: SessionHandle) -> bool {
        let Some(session) = self.sessions.remove(&session_id) else {
            return false;
        };
        let owned: Vec<SubId> = session.owned().iter().copied().collect();
        for sub_id in owned {
            let _ = self.host.end(sub_id, EndReason::Cancelled);
            let _ = self.host.release(sub_id);
            self.remove_sub_tracking(sub_id);
        }
        true
    }

    /// Registers a feed directly and seeds it immediately from `index` via [`GraphReadSession`].
    ///
    /// # Errors
    ///
    /// [`LiveFeedError`] if opening the read session or refreshing the feed fails.
    pub fn register_feed(
        &mut self,
        index: &GraphIndex,
        feed: QueryFeed,
        policy: Box<dyn GraphReadPolicySync>,
        profile: Profile,
    ) -> Result<(VisKey, FeedOutcome), LiveFeedError> {
        let session = index.open_read_session()?;
        let vis_key = self.driver.register(feed, policy, profile);
        let outcome = self
            .driver
            .refresh_one(&vis_key, &session, &mut self.host)
            .ok_or(LiveFeedError::Sub(SubError::UnknownSub(0)))??;
        Ok((vis_key, outcome))
    }

    /// Handles a versioned wire [`ClientFrame`] byte payload from `session_id`.
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::UnknownSession`] if `session_id` is not open, or index failure.
    pub fn handle_client_bytes(
        &mut self,
        session_id: SessionHandle,
        index: &GraphIndex,
        authorizer: &dyn LiveSubAuthorizer,
        bytes: &[u8],
    ) -> Result<Vec<HostFrame>, LiveFeedError> {
        if !self.sessions.contains_key(&session_id) {
            return Err(LiveFeedError::UnknownSession(session_id));
        }
        match ClientFrame::decode(bytes) {
            Ok(frame) => self.handle_client_frame(session_id, index, authorizer, frame),
            Err(_) => Ok(vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Malformed,
            }]),
        }
    }

    /// Handles a decoded [`ClientFrame`] from `session_id`, decoding `SubRegister.query_ir`
    /// with [`SubQuerySpec::decode`], verifying via `authorizer`, and seeding new views
    /// directly from [`GraphReadSession`].
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::UnknownSession`] or [`LiveFeedError::Index`] on storage failure.
    pub fn handle_client_frame(
        &mut self,
        session_id: SessionHandle,
        index: &GraphIndex,
        authorizer: &dyn LiveSubAuthorizer,
        frame: ClientFrame,
    ) -> Result<Vec<HostFrame>, LiveFeedError> {
        if !self.sessions.contains_key(&session_id) {
            return Err(LiveFeedError::UnknownSession(session_id));
        }
        match frame {
            ClientFrame::Register(reg) => {
                let Ok(spec) = SubQuerySpec::decode(&reg.query_ir) else {
                    return Ok(vec![HostFrame::Refused {
                        sub_id: None,
                        refusal: Refusal::Malformed,
                    }]);
                };
                let Some(auth) = authorizer.authorize(&spec, &reg.cap_proof) else {
                    return Ok(vec![HostFrame::Refused {
                        sub_id: None,
                        refusal: Refusal::Unavailable,
                    }]);
                };
                let effective_max_rows = spec
                    .max_rows
                    .map_or(auth.max_rows, |req| auth.max_rows.min(req as usize).max(1));
                let feed = QueryFeed::new(&auth.scope, spec.query, effective_max_rows);
                let vis_key = feed.vis_key();
                let read_session = index.open_read_session()?;
                let had_feed = self.driver.feed(&vis_key).is_some();
                self.driver.register(feed, auth.policy, auth.profile);
                if let Some(Err(err)) =
                    self.driver
                        .refresh_one(&vis_key, &read_session, &mut self.host)
                {
                    if !had_feed {
                        self.driver.unregister(&vis_key);
                    }
                    let refusal = match err {
                        FeedError::Query(CoreQueryError::UnauthorizedGraph) => Refusal::Unavailable,
                        FeedError::Query(_) | FeedError::Encoding => Refusal::Malformed,
                        FeedError::TooManyRows { .. } | FeedError::Host(_) => Refusal::Unavailable,
                    };
                    return Ok(vec![HostFrame::Refused {
                        sub_id: None,
                        refusal,
                    }]);
                }

                let frames = {
                    let host_session = self
                        .sessions
                        .get_mut(&session_id)
                        .ok_or(LiveFeedError::UnknownSession(session_id))?;
                    let verifier = |_: &[u8], _: &[u8]| Some(vis_key);
                    host_session.handle(&mut self.host, &verifier, ClientFrame::Register(reg))
                };
                self.record_frames(session_id, Some(vis_key), &frames);
                Ok(frames)
            }
            other => {
                let frames = {
                    let host_session = self
                        .sessions
                        .get_mut(&session_id)
                        .ok_or(LiveFeedError::UnknownSession(session_id))?;
                    let deny = |_: &[u8], _: &[u8]| None;
                    host_session.handle(&mut self.host, &deny, other)
                };
                self.record_frames(session_id, None, &frames);
                Ok(frames)
            }
        }
    }

    /// Drives every registered feed incrementally from `(commit.applied, commit.retracted)`
    /// plus one [`GraphReadSession`], pumping outbound wire frames for every open session.
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::Index`] or [`LiveFeedError::InvalidTermEncoding`].
    pub fn on_index_commit(
        &mut self,
        index: &GraphIndex,
        commit: &IndexCommitResult,
    ) -> Result<CommitDispatch, LiveFeedError> {
        let added = convert_triples(&commit.applied)?;
        let removed = convert_triples(&commit.retracted)?;
        let read_session = index.open_read_session()?;
        let outcomes = self
            .driver
            .commit_deltas(&added, &removed, &read_session, &mut self.host);
        let frames = self.pump_all_sessions();
        Ok(CommitDispatch { outcomes, frames })
    }

    /// Re-evaluates registered feeds against `index` to detect policy generation changes,
    /// synchronizing `policy_epoch` and emitting `GapReset { reason: PolicyEpoch }` frames.
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::Index`].
    pub fn refresh_policies(&mut self, index: &GraphIndex) -> Result<CommitDispatch, LiveFeedError> {
        let read_session = index.open_read_session()?;
        let outcomes = self.driver.refresh_all(&read_session, &mut self.host);
        let frames = self.pump_all_sessions();
        Ok(CommitDispatch { outcomes, frames })
    }

    /// Revokes one subscription (`EndReason::Revoked`), returning the `Terminated` frame
    /// for its owning session and releasing host state.
    pub fn revoke_sub(&mut self, sub_id: SubId) -> Option<(SessionHandle, Vec<HostFrame>)> {
        let (session_id, _) = *self.sub_owners.get(&sub_id)?;
        let _ = self.host.end(sub_id, EndReason::Revoked);
        let frames = self
            .sessions
            .get_mut(&session_id)
            .map(|s| s.pump(&mut self.host, sub_id))
            .unwrap_or_default();
        self.record_frames(session_id, None, &frames);
        self.remove_sub_tracking(sub_id);
        Some((session_id, frames))
    }

    /// Revokes every subscription bound to `vis_key`, unregisters its feed, and returns all
    /// `Terminated { reason: EndReason::Revoked }` frames grouped by session.
    pub fn revoke_vis_key(&mut self, vis_key: &VisKey) -> Vec<(SessionHandle, Vec<HostFrame>)> {
        let sub_ids: Vec<SubId> = self
            .vis_subs
            .get(vis_key)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default();
        let mut by_session: BTreeMap<SessionHandle, Vec<HostFrame>> = BTreeMap::new();
        for sub_id in sub_ids {
            if let Some((session_id, frames)) = self.revoke_sub(sub_id)
                && !frames.is_empty()
            {
                by_session.entry(session_id).or_default().extend(frames);
            }
        }
        self.driver.unregister(vis_key);
        self.vis_subs.remove(vis_key);
        by_session.into_iter().collect()
    }

    fn pump_all_sessions(&mut self) -> Vec<(SessionHandle, Vec<HostFrame>)> {
        let session_ids: Vec<SessionHandle> = self.sessions.keys().copied().collect();
        let mut out = Vec::new();
        for sid in session_ids {
            let frames = if let Some(session) = self.sessions.get_mut(&sid) {
                session.pump_all(&mut self.host)
            } else {
                Vec::new()
            };
            self.record_frames(sid, None, &frames);
            if !frames.is_empty() {
                out.push((sid, frames));
            }
        }
        out
    }

    fn record_frames(
        &mut self,
        session_id: SessionHandle,
        registered_vis: Option<VisKey>,
        frames: &[HostFrame],
    ) {
        for frame in frames {
            match frame {
                HostFrame::Registered { sub_id } => {
                    if let Some(vis_key) = registered_vis {
                        self.sub_owners.insert(*sub_id, (session_id, vis_key));
                        self.vis_subs.entry(vis_key).or_default().insert(*sub_id);
                    }
                }
                HostFrame::Terminated { sub_id, .. } => {
                    self.remove_sub_tracking(*sub_id);
                }
                _ => {}
            }
        }
    }

    fn remove_sub_tracking(&mut self, sub_id: SubId) {
        if let Some((_, vis_key)) = self.sub_owners.remove(&sub_id)
            && let Some(set) = self.vis_subs.get_mut(&vis_key)
        {
            set.remove(&sub_id);
            if set.is_empty() {
                self.vis_subs.remove(&vis_key);
            }
        }
    }
}

/// [`MaskedMatrix`] bound to a [`GraphIndex`] capability-scoped frontier and policy epoch,
/// failing closed with [`LiveFeedError::StaleMask`] when either moves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexMaskedMatrix {
    matrix: MaskedMatrix,
    index_frontier: Frontier,
}

impl IndexMaskedMatrix {
    /// Builds a capability-masked matrix directly from readable in-scope [`GraphIndex`] rows.
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::Index`] or [`LiveFeedError::InvalidTermEncoding`].
    pub fn build(
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        scope: &VisibilityScope,
    ) -> Result<Self, LiveFeedError> {
        let session = index.open_read_session()?;
        let index_frontier = session.visible_frontier(policy)?;
        let mut scoped_assertions = Vec::new();
        for graph in session.readable_graphs(policy)? {
            let lg = LogicalGraphId::new(graph);
            if !scope.contains(&lg) || !policy.may_read(&lg) {
                continue;
            }
            let pat = Pattern {
                graph,
                subject: None,
                predicate: None,
                object: None,
            };
            let (_, prefix) = plan(&pat);
            let mut after: Option<Vec<u8>> = None;
            loop {
                let lower = match &after {
                    Some(k) => Bound::Excluded(k.as_slice()),
                    None => Bound::Included(prefix.as_slice()),
                };
                let (pairs, more, _) = session.seek_after(Order::Spo, &prefix, lower, ROW_CEILING)?;
                let last = pairs.last().map(|(k, _)| k.clone());
                for (_, t) in pairs {
                    scoped_assertions.push(indexed_to_stored(&t)?);
                }
                if !more {
                    break;
                }
                after = last;
            }
        }
        let snapshot = Snapshot::new(scoped_assertions);
        let matrix = MaskedMatrix::build(&snapshot, policy, scope);
        Ok(Self {
            matrix,
            index_frontier,
        })
    }

    /// Underlying [`MaskedMatrix`].
    #[must_use]
    pub const fn matrix(&self) -> &MaskedMatrix {
        &self.matrix
    }

    /// Verifies this mask matches both the current `policy.authority_generation()` and
    /// `index`'s readable-graph frontier, failing closed with [`LiveFeedError::StaleMask`].
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::StaleMask`] or [`LiveFeedError::Index`].
    pub fn ensure_fresh(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
    ) -> Result<(), LiveFeedError> {
        if policy.authority_generation() != self.matrix.policy_epoch() {
            return Err(LiveFeedError::StaleMask);
        }
        let session = index.open_read_session()?;
        let current_frontier = session.visible_frontier(policy)?;
        if current_frontier != self.index_frontier {
            return Err(LiveFeedError::StaleMask);
        }
        Ok(())
    }
}

fn convert_triples(triples: &[IndexedTriple]) -> Result<Vec<StoredAssertion>, LiveFeedError> {
    let mut out = Vec::with_capacity(triples.len());
    for t in triples {
        out.push(indexed_to_stored(t)?);
    }
    Ok(out)
}

fn indexed_to_stored(t: &IndexedTriple) -> Result<StoredAssertion, LiveFeedError> {
    let subject = CoreTerm::from_bytes(&t.subject).map_err(|_| LiveFeedError::InvalidTermEncoding)?;
    let predicate =
        CoreTerm::from_bytes(&t.predicate).map_err(|_| LiveFeedError::InvalidTermEncoding)?;
    let object = CoreTerm::from_bytes(&t.object).map_err(|_| LiveFeedError::InvalidTermEncoding)?;
    Ok(StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            t.key.record,
        )),
        index: t.key.index,
        graph: LogicalGraphId::new(t.graph),
        triple: CoreTriple::new(subject, predicate, object),
        source_record: None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use id_core::graph::accelerator::VisibilityScope;
    use id_core::graph::live_query::{QueryFeed, SubQuerySpec};
    use id_core::graph::live_sub::{DeltaOp, EndReason, GapReason, HostConfig};
    use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, Refusal, SubRegister};
    use id_core::graph::query::{
        DisclosureProfile, GraphReadPolicy, Profile, Query, TermPattern, TriplePattern, Variable,
    };
    use id_core::graph::term::Term;
    use id_core::signed_envelope::LogicalGraphId;

    use crate::graph_index::{
        AssertionKey, GraphIndex, IndexBatch, IndexDurability, IndexedTriple, RetractionRequest,
    };

    use super::{
        AuthorizedSubscription, GraphIndexLiveAdapter, IndexMaskedMatrix, LiveFeedError,
        LiveSubAuthorizer,
    };

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    fn temp_path() -> PathBuf {
        let id = NEXT_PATH.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "id-graph-live-feed-{}-{id}.redb",
            std::process::id()
        ))
    }

    fn term(s: &str) -> Term {
        Term::typed(1, s.as_bytes().to_vec())
    }

    fn indexed(rec: u8, idx: u32, graph: [u8; 32], s: &str, p: &str, o: &str) -> IndexedTriple {
        IndexedTriple {
            key: AssertionKey {
                record: [rec; 32],
                index: idx,
            },
            graph,
            subject: term(s).to_bytes().unwrap(),
            predicate: term(p).to_bytes().unwrap(),
            object: term(o).to_bytes().unwrap(),
        }
    }

    struct SetPolicy {
        allowed: BTreeSet<[u8; 32]>,
        generation: u64,
    }

    impl GraphReadPolicy for SetPolicy {
        fn may_read(&self, graph: &LogicalGraphId) -> bool {
            self.allowed.contains(graph.as_bytes())
        }

        fn authority_generation(&self) -> u64 {
            self.generation
        }

        fn disclosure_profile(&self) -> DisclosureProfile {
            DisclosureProfile::LowDisclosure
        }
    }

    struct TokenAuthorizer {
        scope: [u8; 32],
        allowed: BTreeSet<[u8; 32]>,
        generation: u64,
    }

    impl LiveSubAuthorizer for TokenAuthorizer {
        fn authorize(
            &self,
            _spec: &SubQuerySpec,
            cap_proof: &[u8],
        ) -> Option<AuthorizedSubscription> {
            if cap_proof != b"valid-cap" {
                return None;
            }
            Some(AuthorizedSubscription {
                scope: self.scope,
                policy: Box::new(SetPolicy {
                    allowed: self.allowed.clone(),
                    generation: self.generation,
                }),
                profile: Profile::INITIAL,
                max_rows: 100,
            })
        }
    }

    fn likes_query() -> Query {
        let s = Variable::new("s").unwrap();
        let o = Variable::new("o").unwrap();
        Query {
            patterns: vec![TriplePattern {
                graph: None,
                subject: Some(TermPattern::Var(s)),
                predicate: Some(TermPattern::Exact(term("likes"))),
                object: Some(TermPattern::Var(o.clone())),
            }],
            projection: vec![o],
            limit: None,
            cursor: None,
        }
    }

    #[test]
    fn adapter_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<GraphIndexLiveAdapter>();
    }

    #[test]
    fn live_adapter_drives_commits_epoch_gap_reset_and_revocation() {
        let g1 = [1u8; 32];
        let g2 = [2u8; 32];
        let path = temp_path();
        let index = GraphIndex::open(&path).unwrap();
        index
            .rebuild([indexed(1, 0, g1, "alice", "likes", "tea")])
            .unwrap();

        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let session = adapter.open_session();
        let auth = TokenAuthorizer {
            scope: [9u8; 32],
            allowed: BTreeSet::from([g1]),
            generation: 3,
        };
        let query = likes_query();
        let query_ir = SubQuerySpec::new(query.clone()).encode().unwrap();

        // Denied capability fails closed without creating a subscription.
        let denied = adapter
            .handle_client_bytes(
                session,
                &index,
                &auth,
                &ClientFrame::Register(SubRegister {
                    query_ir: query_ir.clone(),
                    cap_proof: b"bad-cap".to_vec(),
                    resume: None,
                    initial_credits: 8,
                    page_rows: 16,
                })
                .encode()
                .unwrap(),
            )
            .unwrap();
        assert!(matches!(
            denied.as_slice(),
            [HostFrame::Refused {
                refusal: Refusal::Unavailable,
                ..
            }]
        ));

        // Valid capability seeds snapshot with policy_epoch == 3.
        let reg_frames = adapter
            .handle_client_bytes(
                session,
                &index,
                &auth,
                &ClientFrame::Register(SubRegister {
                    query_ir,
                    cap_proof: b"valid-cap".to_vec(),
                    resume: None,
                    initial_credits: 8,
                    page_rows: 16,
                })
                .encode()
                .unwrap(),
            )
            .unwrap();
        let HostFrame::Registered { sub_id } = reg_frames[0] else {
            panic!("expected Registered");
        };
        assert!(matches!(
            &reg_frames[1],
            HostFrame::SnapshotPage {
                rows,
                watermark,
                complete: true,
                ..
            } if rows.len() == 1 && watermark.policy_epoch == 3
        ));

        // Unreadable graph g2 commit does NOT wake subscriber.
        let hidden_commit = index
            .commit_batch(
                IndexBatch {
                    assertions: vec![indexed(2, 0, g2, "mallory", "likes", "secret")],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .unwrap();
        let hidden_dispatch = adapter.on_index_commit(&index, &hidden_commit).unwrap();
        assert!(hidden_dispatch.frames.is_empty());

        // Readable graph g1 commit delivers Delta Insert, then retraction delivers Delta Retract.
        let add_commit = index
            .commit_batch(
                IndexBatch {
                    assertions: vec![indexed(3, 0, g1, "bob", "likes", "coffee")],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .unwrap();
        let dispatch = adapter.on_index_commit(&index, &add_commit).unwrap();
        assert_eq!(dispatch.frames.len(), 1);
        assert!(matches!(
            &dispatch.frames[0].1[0],
            HostFrame::Delta { batch, .. } if matches!(batch.ops.as_slice(), [DeltaOp::Insert { .. }])
        ));

        let retract_commit = index
            .retract([RetractionRequest {
                graph: g1,
                target: AssertionKey {
                    record: [3; 32],
                    index: 0,
                },
                retraction_record: [99; 32],
            }])
            .unwrap();
        let retract_dispatch = adapter.on_index_commit(&index, &retract_commit).unwrap();
        assert!(matches!(
            &retract_dispatch.frames[0].1[0],
            HostFrame::Delta { batch, .. } if matches!(batch.ops.as_slice(), [DeltaOp::Retract { .. }])
        ));

        // Policy generation bump triggers sync_policy_epoch -> GapReset(PolicyEpoch).
        let vis_key = QueryFeed::new(&[9u8; 32], query, 100).vis_key();
        adapter
            .register_feed(
                &index,
                QueryFeed::new(&[9u8; 32], likes_query(), 100),
                Box::new(SetPolicy {
                    allowed: BTreeSet::from([g1]),
                    generation: 4,
                }),
                Profile::INITIAL,
            )
            .unwrap();
        let gap_dispatch = adapter.refresh_policies(&index).unwrap();
        assert!(matches!(
            gap_dispatch.frames[0].1[0],
            HostFrame::GapReset {
                reason: GapReason::PolicyEpoch,
                ..
            }
        ));
        assert_eq!(adapter.head(&vis_key).policy_epoch, 4);

        // Revocation emits Terminated { reason: EndReason::Revoked } and cleans up.
        let revoked = adapter.revoke_vis_key(&vis_key);
        assert_eq!(revoked.len(), 1);
        assert!(matches!(
            revoked[0].1.as_slice(),
            [HostFrame::Terminated {
                sub_id: sid,
                reason: EndReason::Revoked,
            }] if *sid == sub_id
        ));

        // StaleMask detection on IndexMaskedMatrix when epoch or readable graph changes.
        let mask_policy = SetPolicy {
            allowed: BTreeSet::from([g1]),
            generation: 1,
        };
        let mask = IndexMaskedMatrix::build(&index, &mask_policy, &VisibilityScope::new([LogicalGraphId::new(g1)]))
            .unwrap();
        assert!(mask.ensure_fresh(&index, &mask_policy).is_ok());
        let bumped_policy = SetPolicy {
            allowed: BTreeSet::from([g1]),
            generation: 2,
        };
        assert!(matches!(
            mask.ensure_fresh(&index, &bumped_policy),
            Err(LiveFeedError::StaleMask)
        ));

        drop(index);
        let _ = std::fs::remove_file(path);
    }
}
