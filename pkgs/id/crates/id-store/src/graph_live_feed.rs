//! Live query-feed adapter bridging [`GraphIndex`] incremental commits to [`LiveSubHost`],
//! [`SyncFeedDriver`], and [`HostSession`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Bound;

use id_core::graph::accelerator::{MaskedMatrix, VisibilityScope};
use id_core::graph::cursor::Frontier;
use id_core::graph::live_query::{FeedError, FeedOutcome, GraphReadPolicySync, QueryFeed, SubQuerySpec, SyncFeedDriver};
use id_core::graph::live_sub::{CausalWatermark, EndReason, HostConfig, LiveSubHost, SubError, SubId, VisKey};
use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, HostSession, Refusal};
use id_core::graph::query::{GraphReadPolicy, Profile, QueryError as CoreQueryError, Snapshot, StoredAssertion, TriplePatternSource};
use id_core::graph::term::{Term as CoreTerm, Triple as CoreTriple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

use crate::graph_index::{GraphIndex, IndexCommitResult, IndexError, IndexedTriple, Order, Pattern, ROW_CEILING, plan};

/// Opaque session identifier assigned by [`GraphIndexLiveAdapter`].
pub type SessionHandle = u64;

/// Authorized view parameters produced by [`LiveSubAuthorizer`].
pub struct AuthorizedSubscription {
    /// Capability scope hash isolating this subscriber cohort's [`VisKey`].
    pub scope: [u8; 32],
    /// Thread-safe read policy evaluated when seeding, refreshing, and fencing epochs.
    pub policy: Box<dyn GraphReadPolicySync>,
    /// Operator query execution profile.
    pub profile: Profile,
    /// Maximum rows allowed in the materialized live view.
    pub max_rows: usize,
}

impl fmt::Debug for AuthorizedSubscription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthorizedSubscription").field("scope", &self.scope).field("max_rows", &self.max_rows).finish_non_exhaustive()
    }
}

/// Capability verifier translating `(SubQuerySpec, cap_proof)` into [`AuthorizedSubscription`].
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
    /// Stable machine-readable error class.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Index(e) => e.class(),
            Self::Feed(e) => e.class(),
            Self::Sub(e) => match e {
                SubError::UnknownSub(_) => "unknown_sub",
                SubError::CursorMismatch(_) => "cursor_mismatch",
                SubError::CursorAhead { .. } => "cursor_ahead",
                SubError::EmptyPage => "empty_page",
                SubError::Encode(_) => "encode",
            },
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
impl From<IndexError> for LiveFeedError { fn from(e: IndexError) -> Self { Self::Index(e) } }
impl From<FeedError> for LiveFeedError { fn from(e: FeedError) -> Self { Self::Feed(e) } }
impl From<SubError> for LiveFeedError { fn from(e: SubError) -> Self { Self::Sub(e) } }
impl From<CoreQueryError> for LiveFeedError { fn from(e: CoreQueryError) -> Self { Self::Feed(FeedError::Query(e)) } }

/// Outbound result of an index commit or policy refresh across all registered live feeds.
#[derive(Debug, Default)]
pub struct CommitDispatch {
    /// Per-feed refresh outcomes.
    pub outcomes: Vec<Result<FeedOutcome, FeedError>>,
    /// Outbound wire frames grouped by active session handle.
    pub frames: Vec<(SessionHandle, Vec<HostFrame>)>,
}

/// Thread-safe (`Send + Sync`) store-to-wire live subscription adapter combining [`LiveSubHost`],
/// [`SyncFeedDriver`], and per-connection [`HostSession`]s without cloning snapshots.
pub struct GraphIndexLiveAdapter {
    host: LiveSubHost,
    driver: SyncFeedDriver,
    sessions: BTreeMap<SessionHandle, HostSession>,
    next_session_id: SessionHandle,
    sub_owners: BTreeMap<SubId, (SessionHandle, VisKey)>,
    vis_subs: BTreeMap<VisKey, BTreeSet<SubId>>,
    pending_pump: bool,
}

impl fmt::Debug for GraphIndexLiveAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphIndexLiveAdapter").field("feeds", &self.driver.feed_count()).field("sessions", &self.sessions.len()).finish()
    }
}

impl GraphIndexLiveAdapter {
    /// Creates a new live adapter with `config`.
    #[must_use]
    pub fn new(config: HostConfig) -> Self {
        Self { host: LiveSubHost::new(config), driver: SyncFeedDriver::new(), sessions: BTreeMap::new(), next_session_id: 1, sub_owners: BTreeMap::new(), vis_subs: BTreeMap::new(), pending_pump: false }
    }
    /// Read-only view of [`LiveSubHost`].
    #[must_use]
    pub const fn host(&self) -> &LiveSubHost { &self.host }
    /// Read-only view of [`SyncFeedDriver`].
    #[must_use]
    pub const fn driver(&self) -> &SyncFeedDriver { &self.driver }
    /// Current [`CausalWatermark`] for `vis_key`.
    #[must_use]
    pub fn head(&self, vis_key: &VisKey) -> CausalWatermark { self.host.head(vis_key) }

    /// Opens a new client [`HostSession`] and returns its handle.
    pub fn open_session(&mut self) -> SessionHandle {
        let id = self.next_session_id;
        self.next_session_id = self.next_session_id.saturating_add(1);
        self.sessions.insert(id, HostSession::new());
        id
    }

    /// Closes `session_id`, cancelling and releasing every subscription it owns.
    pub fn close_session(&mut self, session_id: SessionHandle) -> bool {
        let Some(session) = self.sessions.remove(&session_id) else { return false; };
        for sub_id in session.owned().iter().copied().collect::<Vec<_>>() {
            let _ = self.host.end(sub_id, EndReason::Cancelled);
            let _ = self.host.release(sub_id);
            self.remove_sub_tracking(sub_id);
        }
        true
    }

    /// Registers a feed directly and seeds it via [`GraphReadSession`].
    ///
    /// # Errors
    ///
    /// [`LiveFeedError`] if opening the read session or refreshing the feed fails.
    pub fn register_feed(&mut self, index: &GraphIndex, feed: QueryFeed, policy: Box<dyn GraphReadPolicySync>, profile: Profile) -> Result<(VisKey, FeedOutcome), LiveFeedError> {
        let session = index.open_read_session()?;
        let had_feed = self.driver.feed(&feed.vis_key()).is_some();
        let vis_key = self.driver.register(feed, policy, profile);
        let outcome = self.driver.refresh_one(&vis_key, &session, &mut self.host).ok_or(LiveFeedError::Sub(SubError::UnknownSub(0)))??;
        if had_feed && (outcome.head.is_some() || outcome.policy_reset) {
            self.pending_pump = true;
        }
        Ok((vis_key, outcome))
    }

    /// Handles a versioned wire [`ClientFrame`] byte payload from `session_id`.
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::UnknownSession`] or [`LiveFeedError::Index`].
    pub fn handle_client_bytes(&mut self, session_id: SessionHandle, index: &GraphIndex, authorizer: &dyn LiveSubAuthorizer, bytes: &[u8]) -> Result<Vec<HostFrame>, LiveFeedError> {
        if !self.sessions.contains_key(&session_id) { return Err(LiveFeedError::UnknownSession(session_id)); }
        match ClientFrame::decode(bytes) {
            Ok(frame) => self.handle_client_frame(session_id, index, authorizer, frame),
            Err(_) => Ok(vec![HostFrame::Refused { sub_id: None, refusal: Refusal::Malformed }]),
        }
    }

    /// Handles a decoded [`ClientFrame`] from `session_id`.
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::UnknownSession`] or [`LiveFeedError::Index`].
    pub fn handle_client_frame(&mut self, session_id: SessionHandle, index: &GraphIndex, authorizer: &dyn LiveSubAuthorizer, frame: ClientFrame) -> Result<Vec<HostFrame>, LiveFeedError> {
        if !self.sessions.contains_key(&session_id) { return Err(LiveFeedError::UnknownSession(session_id)); }
        match frame {
            ClientFrame::Register(reg) => {
                let Ok(spec) = SubQuerySpec::decode(&reg.query_ir) else {
                    return Ok(vec![HostFrame::Refused { sub_id: None, refusal: Refusal::Malformed }]);
                };
                let Some(auth) = authorizer.authorize(&spec, &reg.cap_proof) else {
                    return Ok(vec![HostFrame::Refused { sub_id: None, refusal: Refusal::Unavailable }]);
                };
                let max_rows = spec.max_rows.map_or(auth.max_rows, |r| auth.max_rows.min(r as usize).max(1));
                let feed = QueryFeed::new(&auth.scope, spec.query, max_rows);
                let vis_key = feed.vis_key();
                let read_session = index.open_read_session()?;
                let had_feed = self.driver.feed(&vis_key).is_some();
                self.driver.register(feed, auth.policy, auth.profile);
                if let Some(Err(err)) = self.driver.refresh_one(&vis_key, &read_session, &mut self.host) {
                    if !had_feed { self.driver.unregister(&vis_key); }
                    let refusal = match err {
                        FeedError::Query(CoreQueryError::UnauthorizedGraph) | FeedError::TooManyRows { .. } | FeedError::Host(_) => Refusal::Unavailable,
                        FeedError::Query(_) | FeedError::Encoding => Refusal::Malformed,
                    };
                    return Ok(vec![HostFrame::Refused { sub_id: None, refusal }]);
                }
                let hs = self.sessions.get_mut(&session_id).ok_or(LiveFeedError::UnknownSession(session_id))?;
                let frames = hs.handle(&mut self.host, &(|_: &[u8], _: &[u8]| Some(vis_key)), ClientFrame::Register(reg));
                self.record_frames(session_id, Some(vis_key), &frames);
                Ok(frames)
            }
            other => {
                let hs = self.sessions.get_mut(&session_id).ok_or(LiveFeedError::UnknownSession(session_id))?;
                let frames = hs.handle(&mut self.host, &(|_: &[u8], _: &[u8]| None), other);
                self.record_frames(session_id, None, &frames);
                Ok(frames)
            }
        }
    }

    /// Drives all registered feeds incrementally from `(commit.applied, commit.retracted)`.
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::Index`] or [`LiveFeedError::InvalidTermEncoding`].
    pub fn on_index_commit(&mut self, index: &GraphIndex, commit: &IndexCommitResult) -> Result<CommitDispatch, LiveFeedError> {
        let added: Vec<_> = commit.applied.iter().map(indexed_to_stored).collect::<Result<_, _>>()?;
        let removed: Vec<_> = commit.retracted.iter().map(indexed_to_stored).collect::<Result<_, _>>()?;
        let rs = index.open_read_session()?;
        let outcomes = self.driver.commit_deltas(&added, &removed, &rs, &mut self.host);
        let any_changed = outcomes.iter().any(|r| matches!(r, Ok(o) if o.head.is_some() || o.policy_reset));
        let frames = if any_changed { self.pump_all_sessions() } else { Vec::new() };
        Ok(CommitDispatch { outcomes, frames })
    }

    /// Refreshes feeds to apply policy generation updates (`GapReset { reason: PolicyEpoch }`).
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::Index`].
    pub fn refresh_policies(&mut self, index: &GraphIndex) -> Result<CommitDispatch, LiveFeedError> {
        let rs = index.open_read_session()?;
        let outcomes = self.driver.refresh_all(&rs, &mut self.host);
        let any_changed = outcomes.iter().any(|r| matches!(r, Ok(o) if o.head.is_some() || o.policy_reset));
        let frames = if any_changed || self.pending_pump { self.pump_all_sessions() } else { Vec::new() };
        Ok(CommitDispatch { outcomes, frames })
    }

    /// Revokes one subscription (`EndReason::Revoked`) and emits its `Terminated` frame.
    pub fn revoke_sub(&mut self, sub_id: SubId) -> Option<(SessionHandle, Vec<HostFrame>)> {
        let (sid, _) = *self.sub_owners.get(&sub_id)?;
        let _ = self.host.end(sub_id, EndReason::Revoked);
        let frames = self.sessions.get_mut(&sid).map(|s| s.pump(&mut self.host, sub_id)).unwrap_or_default();
        self.record_frames(sid, None, &frames);
        self.remove_sub_tracking(sub_id);
        Some((sid, frames))
    }

    /// Revokes every subscription under `vis_key` (`EndReason::Revoked`) and unregisters its feed.
    pub fn revoke_vis_key(&mut self, vis_key: &VisKey) -> Vec<(SessionHandle, Vec<HostFrame>)> {
        let ids: Vec<SubId> = self.vis_subs.get(vis_key).map(|s| s.iter().copied().collect()).unwrap_or_default();
        let mut by_s: BTreeMap<SessionHandle, Vec<HostFrame>> = BTreeMap::new();
        for id in ids {
            if let Some((sid, frames)) = self.revoke_sub(id) && !frames.is_empty() { by_s.entry(sid).or_default().extend(frames); }
        }
        self.driver.unregister(vis_key);
        self.vis_subs.remove(vis_key);
        by_s.into_iter().collect()
    }

    fn pump_all_sessions(&mut self) -> Vec<(SessionHandle, Vec<HostFrame>)> {
        self.pending_pump = false;
        let sids: Vec<SessionHandle> = self.sessions.keys().copied().collect();
        let mut out = Vec::new();
        for sid in sids {
            let frames = self.sessions.get_mut(&sid).map(|s| s.pump_all(&mut self.host)).unwrap_or_default();
            self.record_frames(sid, None, &frames);
            if !frames.is_empty() { out.push((sid, frames)); }
        }
        out
    }

    fn record_frames(&mut self, sid: SessionHandle, reg_vis: Option<VisKey>, frames: &[HostFrame]) {
        for frame in frames {
            match frame {
                HostFrame::Registered { sub_id } => if let Some(vk) = reg_vis {
                    self.sub_owners.insert(*sub_id, (sid, vk));
                    self.vis_subs.entry(vk).or_default().insert(*sub_id);
                },
                HostFrame::Terminated { sub_id, .. } => self.remove_sub_tracking(*sub_id),
                _ => {}
            }
        }
    }

    fn remove_sub_tracking(&mut self, sub_id: SubId) {
        if let Some((_, vk)) = self.sub_owners.remove(&sub_id) && let Some(s) = self.vis_subs.get_mut(&vk) {
            s.remove(&sub_id);
            if s.is_empty() { self.vis_subs.remove(&vk); }
        }
    }
}

/// [`MaskedMatrix`] bound to a [`GraphIndex`] visible frontier and policy epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexMaskedMatrix {
    matrix: MaskedMatrix,
    index_frontier: Frontier,
}

impl IndexMaskedMatrix {
    /// Builds a capability-masked matrix from readable in-scope [`GraphIndex`] rows.
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::Index`] or [`LiveFeedError::InvalidTermEncoding`].
    pub fn build(index: &GraphIndex, policy: &dyn GraphReadPolicy, scope: &VisibilityScope) -> Result<Self, LiveFeedError> {
        let session = index.open_read_session()?;
        let index_frontier = session.visible_frontier(policy)?;
        let mut scoped = Vec::new();
        for graph in session.readable_graphs(policy)? {
            let lg = LogicalGraphId::new(graph);
            if !scope.contains(&lg) || !policy.may_read(&lg) { continue; }
            let (_, prefix) = plan(&Pattern { graph, subject: None, predicate: None, object: None });
            let mut after: Option<Vec<u8>> = None;
            loop {
                let lower = after.as_deref().map_or(Bound::Included(prefix.as_slice()), Bound::Excluded);
                let (pairs, more, _) = session.seek_after(Order::Spo, &prefix, lower, ROW_CEILING)?;
                let last = pairs.last().map(|(k, _)| k.clone());
                for (_, t) in pairs { scoped.push(indexed_to_stored(&t)?); }
                if !more { break; }
                after = last;
            }
        }
        Ok(Self { matrix: MaskedMatrix::build(&Snapshot::new(scoped), policy, scope), index_frontier })
    }

    /// Underlying [`MaskedMatrix`].
    #[must_use]
    pub const fn matrix(&self) -> &MaskedMatrix { &self.matrix }

    /// Verifies `self` matches `policy.authority_generation()` and `index`'s visible frontier.
    ///
    /// # Errors
    ///
    /// [`LiveFeedError::StaleMask`] or [`LiveFeedError::Index`].
    pub fn ensure_fresh(&self, index: &GraphIndex, policy: &dyn GraphReadPolicy) -> Result<(), LiveFeedError> {
        if policy.authority_generation() != self.matrix.policy_epoch()
            || index.open_read_session()?.visible_frontier(policy)? != self.index_frontier
        {
            return Err(LiveFeedError::StaleMask);
        }
        Ok(())
    }
}

fn indexed_to_stored(t: &IndexedTriple) -> Result<StoredAssertion, LiveFeedError> {
    Ok(StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, t.key.record)),
        index: t.key.index,
        graph: LogicalGraphId::new(t.graph),
        triple: CoreTriple::new(
            CoreTerm::from_bytes(&t.subject).map_err(|_| LiveFeedError::InvalidTermEncoding)?,
            CoreTerm::from_bytes(&t.predicate).map_err(|_| LiveFeedError::InvalidTermEncoding)?,
            CoreTerm::from_bytes(&t.object).map_err(|_| LiveFeedError::InvalidTermEncoding)?,
        ),
        source_record: None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicU64, Ordering};

    use id_core::graph::accelerator::VisibilityScope;
    use id_core::graph::live_query::{QueryFeed, SubQuerySpec};
    use id_core::graph::live_sub::{DeltaOp, EndReason, GapReason, HostConfig};
    use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, Refusal, SubRegister};
    use id_core::graph::query::{DisclosureProfile, GraphReadPolicy, Profile, Query, TermPattern, TriplePattern, Variable};
    use id_core::graph::term::Term;
    use id_core::signed_envelope::LogicalGraphId;

    use crate::graph_index::{AssertionKey, GraphIndex, IndexBatch, IndexDurability, IndexedTriple, RetractionEntry};
    use super::{AuthorizedSubscription, GraphIndexLiveAdapter, IndexMaskedMatrix, LiveFeedError, LiveSubAuthorizer};

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);
    fn term(s: &str) -> Term { Term::typed(1, s.as_bytes().to_vec()) }
    fn idx(rec: u8, g: [u8; 32], s: &str, p: &str, o: &str) -> IndexedTriple {
        IndexedTriple { key: AssertionKey { record: [rec; 32], index: 0 }, graph: g, subject: term(s).to_bytes().unwrap(), predicate: term(p).to_bytes().unwrap(), object: term(o).to_bytes().unwrap() }
    }
    struct P(BTreeSet<[u8; 32]>, u64);
    impl GraphReadPolicy for P {
        fn may_read(&self, g: &LogicalGraphId) -> bool { self.0.contains(g.as_bytes()) }
        fn authority_generation(&self) -> u64 { self.1 }
        fn disclosure_profile(&self) -> DisclosureProfile { DisclosureProfile::LowDisclosure }
    }
    struct Auth([u8; 32], BTreeSet<[u8; 32]>, u64);
    impl LiveSubAuthorizer for Auth {
        fn authorize(&self, _s: &SubQuerySpec, cap: &[u8]) -> Option<AuthorizedSubscription> {
            (cap == b"ok").then(|| AuthorizedSubscription { scope: self.0, policy: Box::new(P(self.1.clone(), self.2)), profile: Profile::INITIAL, max_rows: 100 })
        }
    }

    #[test]
    fn live_adapter_roundtrip_smoke() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<GraphIndexLiveAdapter>();
        let (g1, g2) = ([1u8; 32], [2u8; 32]);
        let path = std::env::temp_dir().join(format!("id-live-feed-{}-{}.redb", std::process::id(), NEXT_PATH.fetch_add(1, Ordering::Relaxed)));
        let index = GraphIndex::open(&path).unwrap();
        index.rebuild([idx(1, g1, "a", "likes", "tea")]).unwrap();
        let mut ad = GraphIndexLiveAdapter::new(HostConfig { store_epoch: 1, retention: 16, ring_cap: 8 });
        let sid = ad.open_session();
        let auth = Auth([9u8; 32], BTreeSet::from([g1]), 3);
        let (s, o) = (Variable::new("s").unwrap(), Variable::new("o").unwrap());
        let query = Query { patterns: vec![TriplePattern { graph: None, subject: Some(TermPattern::Var(s)), predicate: Some(TermPattern::Exact(term("likes"))), object: Some(TermPattern::Var(o.clone())) }], projection: vec![o], limit: None, cursor: None };
        let qir = SubQuerySpec::new(query.clone()).encode().unwrap();
        assert!(matches!(ad.handle_client_bytes(sid, &index, &auth, &ClientFrame::Register(SubRegister { query_ir: qir.clone(), cap_proof: b"no".into(), resume: None, initial_credits: 8, page_rows: 16 }).encode().unwrap()).unwrap().as_slice(), [HostFrame::Refused { refusal: Refusal::Unavailable, .. }]));
        let reg = ad.handle_client_bytes(sid, &index, &auth, &ClientFrame::Register(SubRegister { query_ir: qir, cap_proof: b"ok".into(), resume: None, initial_credits: 8, page_rows: 16 }).encode().unwrap()).unwrap();
        let HostFrame::Registered { sub_id } = reg[0] else { panic!("expected Registered, got: {reg:?}"); };
        assert!(matches!(&reg[1], HostFrame::SnapshotPage { rows, watermark, complete: true, .. } if rows.len() == 1 && watermark.policy_epoch == 3));
        let hid = index.commit_batch(IndexBatch { triples: vec![idx(2, g2, "m", "likes", "x")], ..IndexBatch::default() }, IndexDurability::Immediate).unwrap();
        assert!(ad.on_index_commit(&index, &hid).unwrap().frames.is_empty());
        let add = index.commit_batch(IndexBatch { triples: vec![idx(3, g1, "b", "likes", "coffee")], ..IndexBatch::default() }, IndexDurability::Immediate).unwrap();
        assert!(matches!(&ad.on_index_commit(&index, &add).unwrap().frames[0].1[0], HostFrame::Delta { batch, .. } if matches!(batch.ops.as_slice(), [DeltaOp::Insert { .. }])));
        let ret = index.commit_batch(IndexBatch { retractions: vec![RetractionEntry::assertion(g1, AssertionKey { record: [3; 32], index: 0 }, [99; 32])], ..IndexBatch::default() }, IndexDurability::Immediate).unwrap();
        assert!(matches!(&ad.on_index_commit(&index, &ret).unwrap().frames[0].1[0], HostFrame::Delta { batch, .. } if matches!(batch.ops.as_slice(), [DeltaOp::Retract { .. }])));
        let vk = QueryFeed::new(&[9u8; 32], query.clone(), 100).vis_key();
        ad.register_feed(&index, QueryFeed::new(&[9u8; 32], query, 100), Box::new(P(BTreeSet::from([g1]), 4)), Profile::INITIAL).unwrap();
        assert!(matches!(ad.refresh_policies(&index).unwrap().frames[0].1[0], HostFrame::GapReset { reason: GapReason::PolicyEpoch, .. }));
        assert!(matches!(ad.revoke_vis_key(&vk)[0].1.as_slice(), [HostFrame::Terminated { sub_id: x, reason: EndReason::Revoked }] if *x == sub_id));
        let mask = IndexMaskedMatrix::build(&index, &P(BTreeSet::from([g1]), 1), &VisibilityScope::new([LogicalGraphId::new(g1)])).unwrap();
        assert!(mask.ensure_fresh(&index, &P(BTreeSet::from([g1]), 1)).is_ok());
        assert!(matches!(mask.ensure_fresh(&index, &P(BTreeSet::from([g1]), 2)), Err(LiveFeedError::StaleMask)));
        drop(index);
        let _ = std::fs::remove_file(path);
    }
}
