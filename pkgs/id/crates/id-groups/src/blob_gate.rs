//! Who may fetch or observe a blob (P3.4, decision 5).
//!
//! iroh-blobs serves a `get` for any hash to any peer that connects. Under its default
//! observe mode it also answers `observe` with the blob's size and held ranges, for anyone.
//! This module decides each of those requests from the requester's [`EndpointId`] and the hash:
//!
//! - **Fetch** (`get`, and every hash of a `get_many`) is allowed only to a current member of a
//!   world that references the hash. A world references a blob when one of its artifacts or
//!   documents names the hash.
//! - **Observe** needs the same membership, and the server policy must serve observe for that
//!   world. Observe is off by default. A world can narrow it off for its own blobs, but cannot
//!   switch it on.
//! - **Refusals look the same.** A hash that no world references and a hash the requester may
//!   not reach get the same verdict. The decision reads only the reference index and the
//!   membership table, never the blob store.
//! - **Fails closed.** A request from a connection with no known `EndpointId` is refused, and so
//!   is one whose verdict cannot be delivered.
//! - **Local reads are the operator's.** The node's own key and its data directory's client
//!   key — the two keys `build_access_policy` already trusts automatically for writes — may
//!   fetch and observe any blob in the node's own store (see [`decide_with_local`]). The
//!   local CLI and REPL connect with the client key, and locally published content
//!   (documents with no group, plain uploads) is referenced by no world; without this the
//!   gate would lock the operator out of their own store. Local trust extends to no other
//!   peer: a remote requester still needs world membership for every hash.
//!
//! The reference index and the membership query are behind [`WorldAccess`]. [`FoldedWorlds`]
//! answers membership from the folded worlds. The index has a producer now:
//! [`build_reference_index`] over the event store's document references (see
//! `EventStore::document_references`), with [`fold_group_events`] folding the group log for
//! membership, and [`RefreshingWorlds`] swapping fresh folds in as they change. `id serve`
//! wires [`blob_events`] with those pieces whenever it has the node's event store open.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex, RwLock},
    time::Instant,
};

use iroh_base::EndpointId;
use iroh_blobs::{
    Hash,
    provider::events::{
        AbortReason, ConnectMode, EventMask, EventSender, ObserveMode, ProviderMessage,
        RequestMode, RequestUpdate,
    },
};

use id_core::{
    abuse::{AbuseEvaluator, AbusePolicy, BudgetPolicy},
    access::AccessPolicy,
};
use id_events::event_store::{BlockList, BlockLookup};

/// The two questions the gate asks of the world graph. The trait is
/// sync-gating vocabulary owned by the events layer since step 2b of
/// the crate split (#4405); it is re-exported here at its historical
/// path. The implementation over the folded worlds (`FoldedWorlds`)
/// is implemented in `id-worlds` and re-exported at the facade path.
pub use id_events::world_access::WorldAccess;

/// The server's blob policy.
///
/// `observe` is the server default and is off unless enabled. A world in `narrowed` refuses
/// observe for its blobs even when the server allows it. Fetch has no switch: every fetch is
/// decided by membership.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlobPolicy {
    observe: bool,
    narrowed: BTreeSet<String>,
}

impl BlobPolicy {
    /// Serve observe for every world that does not narrow it.
    #[must_use]
    pub const fn with_observe(mut self) -> Self {
        self.observe = true;
        self
    }

    /// Refuse observe for the blobs `world` references, whatever the server default.
    #[must_use]
    pub fn narrow_observe(mut self, world: impl Into<String>) -> Self {
        self.narrowed.insert(world.into());
        self
    }

    /// Whether observe may be served for the blobs `world` references.
    pub fn observe_allowed(&self, world: &str) -> bool {
        self.observe && !self.narrowed.contains(world)
    }
}

/// The two request kinds the gate decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// A `get` or one hash of a `get_many`.
    Fetch,
    /// An `observe`.
    Observe,
}

/// Whether `requester` may make `request` for `hash`.
///
/// Allowed when some world that references `hash` has the requester as a current member and,
/// for an observe, the policy serves observe for that world.
pub fn decide(
    access: &impl WorldAccess,
    policy: &BlobPolicy,
    requester: &EndpointId,
    hash: &Hash,
    request: Request,
) -> bool {
    decide_with_blocks(access, policy, None, requester, hash, request)
}

/// [`decide`], with the operator block list composed in (#2245): a
/// requester blocked by endpoint key is refused fetch and observe alike,
/// member or not. The seam's shape stays the crate's bool verdict (the
/// provider's `AbortReason::Permission` is what a refusal becomes in
/// [`blob_events_with_blocks`]). Pushes are not decided here: a block
/// changes serving only, never what the store ingests.
///
/// `blocks` is `None` for a gate with no list attached — exactly
/// [`decide`]'s behaviour.
pub fn decide_with_blocks(
    access: &impl WorldAccess,
    policy: &BlobPolicy,
    blocks: Option<&dyn BlockList>,
    requester: &EndpointId,
    hash: &Hash,
    request: Request,
) -> bool {
    if let Some(blocks) = blocks {
        // Explicit indeterminate-result policy (#8750): blob serving
        // fails open — a block lookup that cannot answer does not
        // refuse the request — and the failure is logged for the
        // operator instead of being treated as a clean "not blocked".
        // Only a definite block refuses here.
        match blocks.peer_lookup(requester.as_bytes()) {
            BlockLookup::Blocked => return false,
            BlockLookup::Indeterminate(failure) => {
                tracing::warn!(
                    "blob gate: block-list lookup failed ({}); failing open",
                    failure.as_str()
                );
            }
            BlockLookup::Unblocked => {}
        }
    }
    access.worlds_referencing(hash).iter().any(|world| {
        access.is_current_member(world, requester)
            && match request {
                Request::Fetch => true,
                Request::Observe => policy.observe_allowed(world),
            }
    })
}

/// Whether `requester` may make `request` for `hash`, counting local trust.
///
/// A requester in `local_readers` — the node's own key and its data directory's client
/// key, the keys the write policy trusts automatically — may fetch or observe any blob
/// in its own store, referenced or not: that is how the local CLI and REPL keep working
/// when the gate is on, including for locally published content no world references.
/// Everyone else is decided by [`decide`], unchanged.
pub fn decide_with_local(
    access: &impl WorldAccess,
    policy: &BlobPolicy,
    local_readers: &BTreeSet<EndpointId>,
    requester: &EndpointId,
    hash: &Hash,
    request: Request,
) -> bool {
    local_readers.contains(requester) || decide(access, policy, requester, hash, request)
}

/// The verdict for a request from `peer`: allowed only when the peer is known and `allow`
/// says so. An unknown peer is refused.
fn admit(
    peer: Option<&EndpointId>,
    allow: impl FnOnce(&EndpointId) -> bool,
) -> Result<(), AbortReason> {
    match peer {
        Some(id) if allow(id) => Ok(()),
        _ => Err(AbortReason::Permission),
    }
}

/// Build the [`EventSender`] that a provider passes to `BlobsProtocol::new`.
///
/// Fetch, `get_many` and observe are decided by [`decide_with_local`] over `access` and
/// `local_readers`. Pushes are decided by `writes`, as in
/// [`id_core::access::blobs_events`]. Every request is intercepted, so no store read
/// happens before the verdict.
///
/// A background task is spawned on the current Tokio runtime and ends when the sender is
/// dropped.
pub fn blob_events<A: WorldAccess>(
    access: Arc<A>,
    policy: BlobPolicy,
    writes: AccessPolicy,
    local_readers: BTreeSet<EndpointId>,
) -> EventSender {
    blob_events_with_blocks(access, policy, writes, None, local_readers)
}

/// The serving verdict with every rule composed: an operator block
/// (a definite `Blocked` lookup) refuses everyone, local readers
/// included; a local reader not blocked is admitted for any hash;
/// everyone else is decided by [`decide_with_blocks`].
fn decide_gated<A: WorldAccess>(
    access: &A,
    policy: &BlobPolicy,
    blocks: Option<&dyn BlockList>,
    local_readers: &BTreeSet<EndpointId>,
    requester: &EndpointId,
    hash: &Hash,
    request: Request,
) -> bool {
    if let Some(blocks) = blocks {
        if matches!(
            blocks.peer_lookup(requester.as_bytes()),
            BlockLookup::Blocked
        ) {
            return false;
        }
    }
    if local_readers.contains(requester) {
        return true;
    }
    decide_with_blocks(access, policy, blocks, requester, hash, request)
}

/// [`blob_events`], with the operator block list composed into every
/// serving verdict (#2245): a blocked endpoint is refused `get`,
/// `get_many`, and `observe` through the same `AbortReason::Permission`
/// as a non-member, so a refusal still does not reveal which rule made
/// it. Push verdicts are unchanged — writes are ingest, and a block
/// never rejects what a peer sends, only what it is served.
pub fn blob_events_with_blocks<A: WorldAccess>(
    access: Arc<A>,
    policy: BlobPolicy,
    writes: AccessPolicy,
    blocks: Option<Arc<dyn BlockList>>,
    local_readers: BTreeSet<EndpointId>,
) -> EventSender {
    blob_events_with_blocks_and_range_budgets(
        access,
        policy,
        writes,
        blocks,
        local_readers,
        BudgetPolicy::default(),
    )
}

/// [`blob_events_with_blocks`], with an explicit range-serving budget
/// policy. Each transmitted chunk is charged atomically to the peer and
/// every authorized world that references the requested blob.
pub fn blob_events_with_blocks_and_range_budgets<A: WorldAccess>(
    access: Arc<A>,
    policy: BlobPolicy,
    writes: AccessPolicy,
    blocks: Option<Arc<dyn BlockList>>,
    local_readers: BTreeSet<EndpointId>,
    range_budget_policy: BudgetPolicy,
) -> EventSender {
    blob_events_with_blocks_and_range_budgets_and_activity(
        access,
        policy,
        writes,
        blocks,
        local_readers,
        range_budget_policy,
        None,
    )
}

/// [`blob_events_with_blocks_and_range_budgets`], with an optional observer
/// called when an authorized transfer begins sending a blob. The observer is
/// intended for local cache-recency bookkeeping and must not affect the verdict.
pub fn blob_events_with_blocks_and_range_budgets_and_activity<A: WorldAccess>(
    access: Arc<A>,
    policy: BlobPolicy,
    writes: AccessPolicy,
    blocks: Option<Arc<dyn BlockList>>,
    local_readers: BTreeSet<EndpointId>,
    range_budget_policy: BudgetPolicy,
    activity: Option<Arc<dyn Fn(Hash) + Send + Sync>>,
) -> EventSender {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<ProviderMessage>(64);
    let mask = EventMask {
        connected: ConnectMode::Notify,
        get: RequestMode::InterceptLog,
        get_many: RequestMode::InterceptLog,
        push: RequestMode::Intercept,
        observe: ObserveMode::Intercept,
        throttle: iroh_blobs::provider::events::ThrottleMode::Intercept,
    };
    tokio::spawn(async move {
        let mut peers: HashMap<u64, EndpointId> = HashMap::new();
        let range_requests = Arc::new(Mutex::new(HashMap::<(u64, u64), RangeBudgetContext>::new()));
        let mut range_budgets =
            AbuseEvaluator::with_budgets(AbusePolicy::default(), [0; 32], range_budget_policy);
        while let Some(msg) = rx.recv().await {
            match msg {
                ProviderMessage::ClientConnectedNotify(m) => {
                    if let Some(id) = m.endpoint_id {
                        peers.insert(m.connection_id, id);
                    }
                }
                ProviderMessage::ConnectionClosed(m) => {
                    peers.remove(&m.connection_id);
                    range_requests
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .retain(|(connection_id, _), _| *connection_id != m.connection_id);
                }
                ProviderMessage::GetRequestReceived(m) => {
                    let peer = peers.get(&m.connection_id).copied();
                    let mut verdict = admit(peer.as_ref(), |id| {
                        decide_gated(
                            &*access,
                            &policy,
                            blocks.as_deref(),
                            &local_readers,
                            id,
                            &m.request.hash,
                            Request::Fetch,
                        )
                    });
                    let key = (m.connection_id, m.request_id);
                    let mut track_updates = false;
                    if verdict.is_ok() {
                        if let Some(id) = peer {
                            let local = local_readers.contains(&id);
                            let worlds = if local {
                                Vec::new()
                            } else {
                                access
                                    .worlds_referencing(&m.request.hash)
                                    .into_iter()
                                    .filter(|world| access.is_current_member(world, &id))
                                    .collect()
                            };
                            let mut worlds_by_hash = HashMap::new();
                            worlds_by_hash.insert(m.request.hash, worlds);
                            track_updates = insert_range_budget_context(
                                &range_requests,
                                key,
                                RangeBudgetContext::new(
                                    id,
                                    worlds_by_hash,
                                    local,
                                    activity.clone(),
                                ),
                            );
                            if !track_updates {
                                verdict = Err(AbortReason::RateLimited);
                            }
                        }
                    }
                    let response = m.tx.send(verdict).await;
                    if response.is_ok() && track_updates {
                        let requests = Arc::clone(&range_requests);
                        let mut updates = m.rx;
                        tokio::spawn(async move {
                            while let Ok(Some(update)) = updates.recv().await {
                                update_range_transfer_state(&requests, key, update);
                            }
                            requests
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .remove(&key);
                        });
                    } else if track_updates {
                        range_requests
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .remove(&key);
                    }
                }
                ProviderMessage::GetManyRequestReceived(m) => {
                    let peer = peers.get(&m.connection_id).copied();
                    let mut verdict = admit(peer.as_ref(), |id| {
                        m.request.hashes.iter().all(|hash| {
                            decide_gated(
                                &*access,
                                &policy,
                                blocks.as_deref(),
                                &local_readers,
                                id,
                                hash,
                                Request::Fetch,
                            )
                        })
                    });
                    let key = (m.connection_id, m.request_id);
                    let mut track_updates = false;
                    if verdict.is_ok() {
                        if let Some(id) = peer {
                            let local = local_readers.contains(&id);
                            let mut worlds_by_hash = HashMap::new();
                            if !local {
                                for hash in &m.request.hashes {
                                    let worlds = access
                                        .worlds_referencing(hash)
                                        .into_iter()
                                        .filter(|world| access.is_current_member(world, &id))
                                        .collect();
                                    worlds_by_hash.insert(*hash, worlds);
                                }
                            }
                            track_updates = insert_range_budget_context(
                                &range_requests,
                                key,
                                RangeBudgetContext::new(
                                    id,
                                    worlds_by_hash,
                                    local,
                                    activity.clone(),
                                ),
                            );
                            if !track_updates {
                                verdict = Err(AbortReason::RateLimited);
                            }
                        }
                    }
                    let response = m.tx.send(verdict).await;
                    if response.is_ok() && track_updates {
                        let requests = Arc::clone(&range_requests);
                        let mut updates = m.rx;
                        tokio::spawn(async move {
                            while let Ok(Some(update)) = updates.recv().await {
                                update_range_transfer_state(&requests, key, update);
                            }
                            requests
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .remove(&key);
                        });
                    } else if track_updates {
                        range_requests
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .remove(&key);
                    }
                }
                ProviderMessage::ObserveRequestReceived(m) => {
                    let verdict = admit(peers.get(&m.connection_id), |id| {
                        decide_gated(
                            &*access,
                            &policy,
                            blocks.as_deref(),
                            &local_readers,
                            id,
                            &m.request.hash,
                            Request::Observe,
                        )
                    });
                    let _ = m.tx.send(verdict).await;
                }
                ProviderMessage::PushRequestReceived(m) => {
                    let verdict = admit(peers.get(&m.connection_id), |id| writes.can_write(id));
                    let _ = m.tx.send(verdict).await;
                }
                ProviderMessage::Throttle(m) => {
                    let request = {
                        let requests = range_requests
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        requests
                            .get(&(m.connection_id, m.request_id))
                            .map(|context| {
                                if context.local {
                                    None
                                } else {
                                    Some((context.endpoint, context.transfer_state.clone()))
                                }
                            })
                    };
                    let verdict = match request {
                        Some(None) => Ok(()),
                        Some(Some((endpoint, mut transfer_state))) => loop {
                            // Clone out of the watch guard before matching: a
                            // scrutinee temporary lives to the end of the match,
                            // and the guard is not `Send` across the await below.
                            let state = transfer_state.borrow().clone();
                            match state {
                                RangeTransferState::Active(worlds) => {
                                    let now_ms = range_budget_now_ms();
                                    range_budgets.prune_budget_state(now_ms);
                                    break range_budgets
                                        .check_range_budget(
                                            *endpoint.as_bytes(),
                                            &worlds,
                                            m.size,
                                            now_ms,
                                        )
                                        .map_err(|_| AbortReason::RateLimited);
                                }
                                RangeTransferState::Pending | RangeTransferState::Between => {
                                    if transfer_state.changed().await.is_err() {
                                        break Err(AbortReason::RateLimited);
                                    }
                                }
                            }
                        },
                        None => Err(AbortReason::RateLimited),
                    };
                    let _ = m.tx.send(verdict).await;
                }
                _ => {}
            }
        }
    });
    EventSender::new(tx, mask)
}

#[derive(Clone, Debug)]
enum RangeTransferState {
    Pending,
    Active(Vec<String>),
    Between,
}

struct RangeBudgetContext {
    endpoint: EndpointId,
    worlds_by_hash: HashMap<Hash, Vec<String>>,
    fallback_worlds: Vec<String>,
    local: bool,
    activity: Option<Arc<dyn Fn(Hash) + Send + Sync>>,
    transfer_state: tokio::sync::watch::Receiver<RangeTransferState>,
    transfer_state_tx: tokio::sync::watch::Sender<RangeTransferState>,
}

impl RangeBudgetContext {
    fn new(
        endpoint: EndpointId,
        worlds_by_hash: HashMap<Hash, Vec<String>>,
        local: bool,
        activity: Option<Arc<dyn Fn(Hash) + Send + Sync>>,
    ) -> Self {
        let fallback_worlds = worlds_by_hash
            .values()
            .flat_map(|worlds| worlds.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let (transfer_state_tx, transfer_state) =
            tokio::sync::watch::channel(RangeTransferState::Pending);
        Self {
            endpoint,
            worlds_by_hash,
            fallback_worlds,
            local,
            activity,
            transfer_state,
            transfer_state_tx,
        }
    }
}

fn insert_range_budget_context(
    requests: &Arc<Mutex<HashMap<(u64, u64), RangeBudgetContext>>>,
    key: (u64, u64),
    context: RangeBudgetContext,
) -> bool {
    const MAX_CONTEXTS: usize = 4096;
    let mut requests = requests
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if requests.len() >= MAX_CONTEXTS && !requests.contains_key(&key) {
        return false;
    }
    requests.insert(key, context);
    true
}

fn update_range_transfer_state(
    requests: &Arc<Mutex<HashMap<(u64, u64), RangeBudgetContext>>>,
    key: (u64, u64),
    update: RequestUpdate,
) {
    let requests = requests
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(context) = requests.get(&key) else {
        return;
    };
    match update {
        RequestUpdate::Started(started) => {
            let worlds = context
                .worlds_by_hash
                .get(&started.hash)
                .unwrap_or(&context.fallback_worlds)
                .clone();
            if let Some(activity) = &context.activity {
                activity(started.hash);
            }
            context
                .transfer_state_tx
                .send_replace(RangeTransferState::Active(worlds));
        }
        RequestUpdate::Completed(_) | RequestUpdate::Aborted(_) => {
            context
                .transfer_state_tx
                .send_replace(RangeTransferState::Between);
        }
        RequestUpdate::Progress(_) => {}
    }
}

fn range_budget_now_ms() -> u64 {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    u64::try_from(EPOCH.get_or_init(Instant::now).elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use iroh_base::SecretKey;
    use proptest::prelude::*;

    use super::*;

    const WORLDS: [&str; 3] = ["alpha", "beta", "gamma"];

    /// An operator block list naming fixed peers by key (the local
    /// stand-in for the facade's `pull_policy::testing::stub_blocks`,
    /// which folds through the facade's worlds and cannot live here).
    #[derive(Debug, Default)]
    struct StubBlocks {
        peers: std::collections::HashSet<[u8; 32]>,
    }

    impl BlockList for StubBlocks {
        fn is_blocked(&self, kind: id_events::event_store::BlockKind, value: &[u8]) -> bool {
            match kind {
                id_events::event_store::BlockKind::PeerKey => {
                    <[u8; 32]>::try_from(value).is_ok_and(|key| self.peers.contains(&key))
                }
                _ => false,
            }
        }
    }

    fn stub_blocks(peers: &[[u8; 32]]) -> Arc<StubBlocks> {
        Arc::new(StubBlocks {
            peers: peers.iter().copied().collect(),
        })
    }

    fn id(n: u8) -> EndpointId {
        SecretKey::from_bytes(&[n; 32]).public()
    }

    fn blob(n: u8) -> Hash {
        Hash::from_bytes([n; 32])
    }

    #[test]
    fn test_started_authorized_transfer_notifies_blob_activity_observer() {
        let hash = blob(9);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let observer_seen = Arc::clone(&seen);
        let activity: Arc<dyn Fn(Hash) + Send + Sync> = Arc::new(move |hash| {
            observer_seen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(hash);
        });
        let context = RangeBudgetContext::new(
            id(1),
            HashMap::from([(hash, vec!["alpha".to_owned()])]),
            false,
            Some(activity),
        );
        let requests = Arc::new(Mutex::new(HashMap::new()));
        assert!(insert_range_budget_context(&requests, (1, 2), context));

        update_range_transfer_state(
            &requests,
            (1, 2),
            RequestUpdate::Started(iroh_blobs::provider::events::TransferStarted {
                index: 0,
                hash,
                size: 1024,
            }),
        );

        assert_eq!(
            *seen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            [hash]
        );
    }

    /// Membership and references as plain lists, read by both `decide` and [`spec`].
    #[derive(Debug, Default)]
    struct Table {
        members: Vec<(String, EndpointId)>,
        refs: Vec<(Hash, String)>,
    }

    impl WorldAccess for Table {
        fn is_current_member(&self, world: &str, requester: &EndpointId) -> bool {
            self.members
                .iter()
                .any(|(w, m)| w == world && m == requester)
        }

        fn worlds_referencing(&self, hash: &Hash) -> Vec<String> {
            self.refs
                .iter()
                .filter(|(h, _)| h == hash)
                .map(|(_, w)| w.clone())
                .collect()
        }
    }

    /// The rule as a scan of the lists: some world names the hash, the requester is a member
    /// of it, and an observe is served only where the policy serves observe.
    fn spec(t: &Table, p: &BlobPolicy, r: &EndpointId, h: &Hash, req: Request) -> bool {
        t.refs.iter().any(|(rh, w)| {
            rh == h
                && t.members.iter().any(|(mw, m)| mw == w && m == r)
                && (req == Request::Fetch || (p.observe && !p.narrowed.contains(w)))
        })
    }

    fn one_world(member: EndpointId, hash: Hash) -> Table {
        Table {
            members: vec![("docs".to_owned(), member)],
            refs: vec![(hash, "docs".to_owned())],
        }
    }

    #[test]
    #[test]
    fn a_local_reader_fetches_an_unreferenced_blob_but_a_stranger_cannot() {
        // No world references blob(9) and nobody is a member of anything: the
        // membership rule alone refuses everyone, which is the lockout the local
        // trust exists to prevent for the operator's own keys.
        let t = Table::default();
        let p = BlobPolicy::default();
        let local = BTreeSet::from([id(7)]);
        assert!(decide_with_local(
            &t,
            &p,
            &local,
            &id(7),
            &blob(9),
            Request::Fetch
        ));
        assert!(!decide_with_local(
            &t,
            &p,
            &local,
            &id(8),
            &blob(9),
            Request::Fetch
        ));
        // Local trust also covers observe of the operator's own store, even
        // when the server policy leaves observe off for worlds.
        assert!(decide_with_local(
            &t,
            &p,
            &local,
            &id(7),
            &blob(9),
            Request::Observe
        ));
    }

    #[test]
    fn a_non_member_is_refused_fetch_and_observe() {
        let t = one_world(id(1), blob(9));
        let p = BlobPolicy::default().with_observe();
        assert!(!decide(&t, &p, &id(2), &blob(9), Request::Fetch));
        assert!(!decide(&t, &p, &id(2), &blob(9), Request::Observe));
    }

    #[test]
    fn a_member_of_the_referencing_world_fetches() {
        let t = one_world(id(1), blob(9));
        assert!(decide(
            &t,
            &BlobPolicy::default(),
            &id(1),
            &blob(9),
            Request::Fetch
        ));
    }

    #[test]
    fn a_blocked_member_is_refused_fetch_and_observe() {
        // #2245: the block composes over membership — a current member
        // blocked by endpoint key is served nothing.
        let t = one_world(id(1), blob(9));
        let p = BlobPolicy::default().with_observe();
        let blocks = stub_blocks(&[*id(1).as_bytes()]);
        for request in [Request::Fetch, Request::Observe] {
            assert!(!decide_with_blocks(
                &t,
                &p,
                Some(&*blocks),
                &id(1),
                &blob(9),
                request
            ));
        }
        // A list that blocks someone else leaves the member's verdict
        // exactly what membership decides.
        let blocks = stub_blocks(&[*id(2).as_bytes()]);
        assert!(decide_with_blocks(
            &t,
            &p,
            Some(&*blocks),
            &id(1),
            &blob(9),
            Request::Fetch
        ));
    }

    #[test]
    fn a_member_of_an_unrelated_world_is_refused() {
        let t = Table {
            members: vec![("other".to_owned(), id(1))],
            refs: vec![(blob(9), "docs".to_owned())],
        };
        let p = BlobPolicy::default().with_observe();
        assert!(!decide(&t, &p, &id(1), &blob(9), Request::Fetch));
        assert!(!decide(&t, &p, &id(1), &blob(9), Request::Observe));
    }

    #[test]
    fn observe_is_refused_by_default_even_for_a_member() {
        let t = one_world(id(1), blob(9));
        assert!(!BlobPolicy::default().observe_allowed("docs"));
        assert!(!decide(
            &t,
            &BlobPolicy::default(),
            &id(1),
            &blob(9),
            Request::Observe
        ));
        assert!(decide(
            &t,
            &BlobPolicy::default(),
            &id(1),
            &blob(9),
            Request::Fetch
        ));
    }

    #[test]
    fn observe_is_allowed_for_a_member_when_the_server_enables_it() {
        let t = one_world(id(1), blob(9));
        let p = BlobPolicy::default().with_observe();
        assert!(decide(&t, &p, &id(1), &blob(9), Request::Observe));
    }

    #[test]
    fn a_world_can_narrow_observe_off_while_the_server_allows_it() {
        let t = one_world(id(1), blob(9));
        let p = BlobPolicy::default().with_observe().narrow_observe("docs");
        assert!(!decide(&t, &p, &id(1), &blob(9), Request::Observe));
        assert!(decide(&t, &p, &id(1), &blob(9), Request::Fetch));
    }

    #[test]
    fn a_narrowed_world_does_not_hide_observe_from_another_referencing_world() {
        let t = Table {
            members: vec![("docs".to_owned(), id(1)), ("team".to_owned(), id(1))],
            refs: vec![(blob(9), "docs".to_owned()), (blob(9), "team".to_owned())],
        };
        let p = BlobPolicy::default().with_observe().narrow_observe("docs");
        assert!(decide(&t, &p, &id(1), &blob(9), Request::Observe));
    }

    #[test]
    fn an_unknown_hash_is_refused_like_a_denied_one() {
        let t = one_world(id(1), blob(9));
        let p = BlobPolicy::default().with_observe();
        for request in [Request::Fetch, Request::Observe] {
            // Unknown: no world names blob(5). Denied: a stranger asks for blob(9).
            let unknown = decide(&t, &p, &id(1), &blob(5), request);
            let denied = decide(&t, &p, &id(2), &blob(9), request);
            assert!(!unknown && !denied, "{request:?}");
        }
    }

    proptest! {
        #[test]
        fn decide_matches_the_spec_for_every_pair(
            members in proptest::collection::vec((0usize..3, 1u8..6), 0..12),
            refs in proptest::collection::vec((1u8..6, 0usize..3), 0..12),
            observe in any::<bool>(),
            narrowed in proptest::collection::vec(0usize..3, 0..3),
        ) {
            let t = Table {
                members: members
                    .iter()
                    .map(|&(w, k)| (WORLDS[w].to_owned(), id(k)))
                    .collect(),
                refs: refs
                    .iter()
                    .map(|&(h, w)| (blob(h), WORLDS[w].to_owned()))
                    .collect(),
            };
            let mut p = BlobPolicy::default();
            if observe {
                p = p.with_observe();
            }
            for &w in &narrowed {
                p = p.narrow_observe(WORLDS[w]);
            }
            for requester in 1u8..=6 {
                for hash in 1u8..=5 {
                    for request in [Request::Fetch, Request::Observe] {
                        let got = decide(&t, &p, &id(requester), &blob(hash), request);
                        let want = spec(&t, &p, &id(requester), &blob(hash), request);
                        prop_assert_eq!(
                            got,
                            want,
                            "requester {} hash {} {:?}",
                            requester,
                            hash,
                            request
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod producer_tests {
    use std::collections::{BTreeMap, HashMap};

    use iroh_base::SecretKey;
    use p2panda_core::Hash as PandaHash;

    use super::*;
    use crate::groups::policy::Policy;
    use crate::groups::{Body, Create, Event, MemberOp, Template};

    fn id(n: u8) -> EndpointId {
        SecretKey::from_bytes(&[n; 32]).public()
    }

    fn blob(n: u8) -> Hash {
        Hash::from_bytes([n; 32])
    }
}
