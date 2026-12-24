//! `LogSync` between two stores, over iroh (P3.2).
//!
//! A session is one stream pair on the raw-header [`SYNC_ALPN`] compatibility ALPN or the
//! signed-carrier [`SYNC_ALPN_V2`] ALPN. The initiator sends a [`Request`] with the topic and the
//! method it chose ([`choose`]), and the responder answers with an [`Answer`]. If both agree on
//! `LogSync`, each side runs `p2panda-sync`'s `LogSync` on its [`SharedEventStore`] over the stream;
//! if both agree on range sync, each side runs a range session (`event_store::sync`) on the same
//! stream pair, over the same store (#179).
//!
//! A group-sync initiator is not built yet. When one calls `sync_with`, it must persist successful
//! completion after that call returns successfully, keyed by topic and peer, for later selection.
//! Completion recording is deferred until that initiator exists.
//!
//! Three decisions shape the session:
//!
//! - **Arrival order is the write path.** Each operation is handed to an ingest worker, which verifies
//!   and stores the arrivals in order, in batches, with [`SharedEventStore::ingest_batch`]. A batch is
//!   one write transaction, so one fsync, and the worker runs on a blocking thread so a write does not
//!   hold the runtime. The events are not read back from `p2panda-sync`'s broadcast channel. A slow
//!   reader of that channel loses events without an error, so the events are never taken from it.
//! - **A refused event does not end the session.** A refusal (past a fork point, or over the waiting
//!   caps) is counted in [`Tally`] and the batch goes on. One conflict must not drop the events after
//!   it, which is the failure that range sync had (P3.1a).
//! - **`LogSync` sends each author's applied prefix, and no fork proof.** A store that has forked an
//!   author sends the prefix up to the fork point. `LogSync` compares heights, not heads, so it cannot
//!   see a fork, and the receiver never learns of one from it. Range sync and the proof exchange
//!   (P3.1) carry proofs.
//!
//! Every stage runs under one deadline, so a silent peer ends the session with [`SyncError::Timeout`].
//! A task of its own reads the stream, because `LogSync` selects between reading and writing and a
//! read cancelled midway would lose bytes of a frame.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_lite::{StreamExt, stream};
use futures_util::sink;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::protocol::{AcceptError, ProtocolHandler};
use iroh::{Endpoint, EndpointAddr};
use iroh_base::EndpointId;
use p2panda_core::Hash;
use p2panda_store::topics::TopicStore;
use p2panda_sync::protocols::{LogSync, LogSyncEvent, LogSyncMessage, LogSyncMetrics};
use p2panda_sync::traits::Protocol;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::{broadcast, mpsc};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;

use id_core::admission_gate::AdmissionContext;
use id_core::connectivity::connect;
use id_core::frames::{read_frame, write_frame};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_core::sync_history::SyncHistory;
use id_core::sync_method::{Answer, Estimate, Request, SyncMethod, SyncStats, SyncSupport, choose};
use id_core::time::unix_ms;
use id_events::event_store::sync::RangeStore;
use id_events::event_store::{BlockLookup, Ingest};
use id_events::pull_policy::PullGate;
use id_store::admission::OperationId;
use id_store::chain::ChainExt;
use id_store::store_traits::{ChainLog, EventStoreBackend, SharedEventStore};

use crate::admission::{SYNC_DOMAIN, SyncAdmission, SyncAdmissionOutcome};

/// The ALPN for raw-header compatibility sessions. Range sync joins as a method of the same
/// session, and the first frame is the [`Request`]. New admitted sessions use [`SYNC_ALPN_V2`].
/// `serve`'s own range sessions (P3.1) run on their own ALPN, `/id-range-sync/1`
/// ([`id_events::event_store::sync::ALPN`]) — a deliberate, documented split (#179), so no
/// second, unlabelled session shape shares this one either.
pub const SYNC_ALPN: &[u8] = b"/id-sync/1";

/// Versioned ALPN for signed-carrier LogSync sessions. Peers that only implement
/// [`SYNC_ALPN`] fail during protocol negotiation instead of agreeing to an incompatible
/// raw-header session.
pub const SYNC_ALPN_V2: &[u8] = b"/id-sync/2";

/// How long one side may spend on a session. A peer that stops answering ends it at this deadline.
pub const SESSION_DEADLINE: Duration = Duration::from_secs(60);

/// Events the broadcast channel holds. Nothing reads them (see the module docs), so this only has
/// to be nonzero.
const EVENT_BUFFER: usize = 16;

/// Operations the ingest worker takes in one write transaction, at most.
const INGEST_BATCH: usize = 256;

/// Total arrivals one batch may hold, refusals included. [`INGEST_BATCH`] caps the headers a
/// batch stores, but a refusal is not stored, so a header-only cap never fires on a refused
/// stream: every arrival restarts the batch's idle grace, and a peer streaming refusals spaced
/// inside the grace would hold one batch open forever — nothing commits, and the refusals are
/// never tallied (#1537). Counting every arrival towards this cap ends such a batch; the
/// refusals are tallied and any headers queued with them commit.
const BATCH_MAX_ARRIVALS: usize = INGEST_BATCH;

/// How long the ingest worker waits for more arrivals before committing a batch that is not
/// full. A batch is one write transaction, so a batch per arrival pays one commit (and one
/// fsync) per operation. Arrivals are paced by the peer's page reads and the stream, not by
/// this worker, so without a grace the batch collapses to whatever has arrived in the instant
/// the worker wakes, and a bulk session pays a commit for nearly every operation.
const BATCH_GRACE: Duration = Duration::from_millis(5);

/// How often the ingest worker re-checks the arrivals channel while it waits out
/// [`BATCH_GRACE`]. The worker runs on a blocking thread, so sleeping is safe.
const BATCH_POLL: Duration = Duration::from_micros(250);

/// Operations the stream may queue for the ingest worker before it waits for the worker.
const ARRIVAL_BUFFER: usize = 256;

/// Why a sync session failed. A refused event is not an error: it is counted in [`Tally`].
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    /// The session did not finish within its deadline.
    #[error("the sync session did not finish within {0:?}")]
    Timeout(Duration),
    /// The peer could not be reached.
    #[error("connecting to the peer: {0}")]
    Connect(String),
    /// A stream failed, or closed before the session finished.
    #[error("the sync stream: {0}")]
    Stream(String),
    /// A frame does not decode.
    #[error("a sync frame does not decode: {0}")]
    Frame(String),
    /// The responder refused the method.
    #[error("the peer refused {0:?}")]
    Refused(SyncMethod),
    /// The pull policy refuses this peer. The responder answers `Refuse`, and no event is sent.
    #[error("the pull policy refuses this peer")]
    PullRefused,
    /// The responder answered a different method from the one requested.
    #[error("the peer answered {answered:?} to a request for {requested:?}")]
    Mismatch {
        /// The method the initiator asked for.
        requested: SyncMethod,
        /// The method the responder answered.
        answered: SyncMethod,
    },
    /// Range sync, the agreed [`SyncMethod::Range`], failed.
    #[error("range sync: {0}")]
    Range(String),
    /// The event store failed.
    #[error("the event store: {0}")]
    Store(String),
    /// `LogSync` failed.
    #[error("LogSync: {0}")]
    LogSync(String),
}

/// What one side did with the events it received in a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Events stored and applied.
    pub accepted: u32,
    /// Events the store already had. A session that sends only what the other side lacks has none.
    pub duplicates: u32,
    /// Events held for a dependency that has not arrived.
    pub held: u32,
    /// Events the store refused: past a fork point, over the waiting caps, or malformed. Each is
    /// counted, and the session goes on.
    pub refused: u32,
    /// Events that named a fork. The conflicting headers are stored as the proof.
    pub forks: u32,
    /// Events stored but voided by the membership layer. They do not apply, and they still count
    /// as present.
    pub voided: u32,
}

impl Tally {
    const fn record(&mut self, outcome: &Ingest) {
        match outcome {
            Ingest::Accepted { .. } => self.accepted += 1,
            Ingest::Duplicate { .. } => self.duplicates += 1,
            Ingest::Fork { .. } => self.forks += 1,
            Ingest::Waiting { .. } => self.held += 1,
            Ingest::Refused(_) => self.refused += 1,
            Ingest::Voided { .. } => self.voided += 1,
        }
    }
}

/// The result of one session, on one side.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// The method both sides ran.
    pub method: SyncMethod,
    /// What this side stored.
    pub received: Tally,
    /// `LogSync`'s counts for the session. `sent_operations` is what this side sent.
    pub metrics: LogSyncMetrics,
}

impl Outcome {
    /// This session as [`id_core::sync_history::SyncHistory::complete`]
    /// records it, so the next [`choose`] for the peer has an estimate.
    #[must_use]
    pub fn completed_session(&self, completed_ms: u64) -> id_core::sync_history::CompletedSession {
        id_core::sync_history::CompletedSession {
            completed_ms,
            sent: u64::try_from(self.metrics.sent_operations).unwrap_or(u64::MAX),
            received: u64::try_from(self.metrics.received_operations).unwrap_or(u64::MAX),
            method: self.method,
        }
    }
}

/// Resolves the trusted admission context for an authenticated Iroh peer and sync topic.
/// Implementations must derive identity and tenant scope from local policy; never from an
/// envelope supplied by the peer.
pub trait SyncAdmissionContextResolver: Send + Sync {
    /// Returns the context to bind to carriers received from `peer` on `topic`.
    fn resolve(&self, peer: EndpointId, topic: Hash) -> Result<AdmissionContext, String>;
}

impl<F> SyncAdmissionContextResolver for F
where
    F: Fn(EndpointId, Hash) -> Result<AdmissionContext, String> + Send + Sync,
{
    fn resolve(&self, peer: EndpointId, topic: Hash) -> Result<AdmissionContext, String> {
        self(peer, topic)
    }
}

/// Per-session identity and admission policy for signed LogSync carriers.
///
/// The local signing key signs outgoing carrier envelopes. Incoming contexts are resolved from
/// the authenticated Iroh peer ID and topic, then `SyncAdmission` runs the fixed gate, replay
/// ledger, hooks, commit-time reauthorization and store commit. `SyncProtocol::new` and
/// [`sync_with`] use signed carrier admission. The explicit compatibility methods
/// [`SyncProtocol::new_legacy`] and [`sync_with_legacy`] retain raw-header sessions. Admitted
/// carriers commit one operation at a time because the pipeline owns each commit; a bulk-resync
/// batch admission API remains a future optimization and must preserve per-operation gate order.
#[derive(Clone)]
pub struct SyncAdmissionConfig {
    admission: Arc<SyncAdmission>,
    signing_key: Arc<ed25519_dalek::SigningKey>,
    local_context: AdmissionContext,
    context_resolver: Arc<dyn SyncAdmissionContextResolver>,
}

impl std::fmt::Debug for SyncAdmissionConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SyncAdmissionConfig")
            .field("local_principal", &self.local_context.principal())
            .field("tenant_scope", &self.local_context.tenant_scope())
            .finish_non_exhaustive()
    }
}

impl SyncAdmissionConfig {
    /// Creates the explicit signed-carrier session configuration.
    #[must_use]
    pub fn new(
        admission: Arc<SyncAdmission>,
        signing_key: ed25519_dalek::SigningKey,
        local_context: AdmissionContext,
        context_resolver: Arc<dyn SyncAdmissionContextResolver>,
    ) -> Self {
        Self {
            admission,
            signing_key: Arc::new(signing_key),
            local_context,
            context_resolver,
        }
    }

    fn resolve_context(
        &self,
        peer: EndpointId,
        topic: Hash,
    ) -> Result<AdmissionContext, SyncError> {
        self.context_resolver
            .resolve(peer, topic)
            .map_err(SyncError::Frame)
    }

    fn sign_carrier(&self, payload: &[u8]) -> Result<Envelope, SyncError> {
        let body = Body {
            domain: SYNC_DOMAIN.to_owned(),
            context: self.local_context.tenant_scope().to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: self.local_context.principal().to_owned(),
            key: self.signing_key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload)
                .map_err(|error| SyncError::Frame(error.to_string()))?,
            payload_length: u64::try_from(payload.len())
                .map_err(|error| SyncError::Frame(error.to_string()))?,
        };
        Envelope::sign(body, payload.to_vec(), &self.signing_key)
            .map_err(|error| SyncError::Frame(error.to_string()))
    }
}

#[derive(Clone)]
struct AdmissionSession {
    config: Arc<SyncAdmissionConfig>,
    inbound_context: AdmissionContext,
}

/// Serves sync sessions on [`SYNC_ALPN_V2`] when built with [`Self::new`], or [`SYNC_ALPN`] with
/// [`Self::new_legacy`] for peers that still require raw-header compatibility.
#[derive(Clone, Debug)]
pub struct SyncProtocol<S> {
    store: SharedEventStore<S>,
    support: Arc<dyn SyncSupport>,
    gate: PullGate,
    admission: Option<Arc<SyncAdmissionConfig>>,
}

impl<S> SyncProtocol<S> {
    /// Serves `store` with signed LogSync carrier admission enabled.
    #[must_use]
    pub fn new(
        store: SharedEventStore<S>,
        support: impl SyncSupport + 'static,
        gate: PullGate,
        admission: Arc<SyncAdmissionConfig>,
    ) -> Self {
        Self::with_admission(store, support, gate, admission)
    }

    /// Serves raw-header LogSync sessions for explicit compatibility with older peers.
    #[must_use]
    pub fn new_legacy(
        store: SharedEventStore<S>,
        support: impl SyncSupport + 'static,
        gate: PullGate,
    ) -> Self {
        Self {
            store,
            support: Arc::new(support),
            gate,
            admission: None,
        }
    }

    /// Serves `store` with signed LogSync carrier admission enabled.
    #[must_use]
    pub fn with_admission(
        store: SharedEventStore<S>,
        support: impl SyncSupport + 'static,
        gate: PullGate,
        admission: Arc<SyncAdmissionConfig>,
    ) -> Self {
        Self {
            store,
            support: Arc::new(support),
            gate,
            admission: Some(admission),
        }
    }
}

impl<S: EventStoreBackend> ProtocolHandler for SyncProtocol<S>
where
    SharedEventStore<S>: RangeStore,
{
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let mut sessions = JoinSet::new();
        let peer = conn.remote_id();
        while let Ok((send, recv)) = conn.accept_bi().await {
            let store = self.store.clone();
            let support = Arc::clone(&self.support);
            let gate = self.gate.clone();
            let admission = self.admission.clone();
            sessions.spawn(async move {
                if let Err(error) = answer_inner(
                    &store,
                    support.as_ref(),
                    &gate,
                    peer,
                    send,
                    recv,
                    SESSION_DEADLINE,
                    admission,
                )
                .await
                {
                    tracing::debug!("sync: session ended: {error}");
                }
            });
        }
        sessions.shutdown().await;
        Ok(())
    }
}

/// Syncs `topic` with `peer`, within `deadline`. The method is chosen from `stats` by [`choose`].
/// The session runs only if the responder agrees to that method.
///
/// Raw-header compatibility mode. It does not run signed carrier admission; use [`sync_with`]
/// for retained-data sessions.
///
/// # Errors
///
/// Returns [`SyncError::Timeout`] if the session does not finish within `deadline`, and an error
/// for a refused, mismatched or failed step.
pub async fn sync_with_legacy<S: EventStoreBackend>(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
    store: &SharedEventStore<S>,
    topic: Hash,
    stats: &impl SyncStats,
    deadline: Duration,
) -> Result<Outcome, SyncError>
where
    SharedEventStore<S>: RangeStore,
{
    sync_with_inner(endpoint, peer, store, topic, stats, deadline, None).await
}

/// The group-sync initiator (IDEA-0208): it keeps a [`SyncHistory`] per topic and peer, so each
/// session's method comes from a stated estimate instead of a default, and records every completed
/// session for the next choice.
///
/// The caller supplies the chain count it holds for the topic (`C` in [`choose`]) and the clock;
/// [`SyncHistory::to_bytes`] gives the history to persist across restarts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Initiator {
    history: SyncHistory,
}

impl Initiator {
    /// An initiator with no history: every peer starts unbootstrapped, so its first session runs
    /// `LogSync`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// An initiator resuming a persisted history.
    #[must_use]
    pub const fn from_history(history: SyncHistory) -> Self {
        Self { history }
    }

    /// The history, for persisting.
    #[must_use]
    pub const fn history(&self) -> &SyncHistory {
        &self.history
    }

    /// Count `events` local writes on `topic`; every known peer of the topic lacks them until its
    /// next session.
    pub fn note_local_writes(&mut self, topic: Hash, events: u64) {
        self.history.note_local_writes(topic.as_bytes(), events);
    }

    /// The estimate the next session with `peer` on `topic` would use.
    #[must_use]
    pub fn estimate(&self, topic: Hash, peer: EndpointId, chains: u64, now_ms: u64) -> Estimate {
        self.history
            .estimate(topic.as_bytes(), peer.as_bytes(), chains, now_ms)
    }

    /// Run one session with `peer` on `topic` and record it. With `admission`, the session is
    /// signed and admitted as [`sync_with`] does; without, it is a legacy session. A failed session
    /// is not recorded, so the next attempt uses the same estimate.
    ///
    /// # Errors
    ///
    /// The session's [`SyncError`].
    #[allow(clippy::too_many_arguments)]
    pub async fn sync<S: EventStoreBackend>(
        &mut self,
        endpoint: &Endpoint,
        peer: EndpointAddr,
        store: &SharedEventStore<S>,
        topic: Hash,
        chains: u64,
        now_ms: u64,
        deadline: Duration,
        admission: Option<Arc<SyncAdmissionConfig>>,
    ) -> Result<Outcome, SyncError>
    where
        SharedEventStore<S>: RangeStore,
    {
        let peer_id = peer.id;
        let estimate = self.estimate(topic, peer_id, chains, now_ms);
        let outcome =
            sync_with_inner(endpoint, peer, store, topic, &estimate, deadline, admission).await?;
        self.history.complete(
            topic.as_bytes(),
            peer_id.as_bytes(),
            outcome.completed_session(now_ms),
        );
        Ok(outcome)
    }
}

/// Syncs `topic` with `peer`, signing outgoing LogSync operations and admitting incoming signed
/// carriers through `admission`.
pub async fn sync_with<S: EventStoreBackend>(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
    store: &SharedEventStore<S>,
    topic: Hash,
    stats: &impl SyncStats,
    deadline: Duration,
    admission: Arc<SyncAdmissionConfig>,
) -> Result<Outcome, SyncError>
where
    SharedEventStore<S>: RangeStore,
{
    sync_with_inner(
        endpoint,
        peer,
        store,
        topic,
        stats,
        deadline,
        Some(admission),
    )
    .await
}

async fn sync_with_inner<S: EventStoreBackend>(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
    store: &SharedEventStore<S>,
    topic: Hash,
    stats: &impl SyncStats,
    deadline: Duration,
    admission: Option<Arc<SyncAdmissionConfig>>,
) -> Result<Outcome, SyncError>
where
    SharedEventStore<S>: RangeStore,
{
    let method = choose(stats);
    let session = async {
        let alpn = if admission.is_some() {
            SYNC_ALPN_V2
        } else {
            SYNC_ALPN
        };
        if admission.is_some() && method != SyncMethod::Log {
            return Err(SyncError::Refused(method));
        }
        let conn = connect(endpoint, peer, alpn)
            .await
            .map_err(|error| SyncError::Connect(format!("{error:#}")))?;
        let admission_session = match (method, admission) {
            (SyncMethod::Log, Some(config)) => Some(AdmissionSession {
                inbound_context: config.resolve_context(conn.remote_id(), topic)?,
                config,
            }),
            _ => None,
        };
        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|error| SyncError::Stream(error.to_string()))?;
        send_message(&mut send, &Request { topic, method }).await?;
        match next_message::<Answer>(&mut recv).await? {
            Answer::Agree(answered) if answered == method => {}
            Answer::Agree(answered) => {
                return Err(SyncError::Mismatch {
                    requested: method,
                    answered,
                });
            }
            Answer::Refuse => return Err(SyncError::Refused(method)),
        }
        let outcome = run_agreed(store, topic, method, send, recv, true, admission_session).await?;
        conn.close(0_u32.into(), b"done");
        Ok(outcome)
    };
    match timeout(deadline, session).await {
        Ok(result) => result,
        Err(_) => Err(SyncError::Timeout(deadline)),
    }
}

/// Answers one signed-carrier session on `send` and `recv`: reads the request, agrees or refuses,
/// and runs the agreed method through `admission`.
///
/// The responder does not choose the method. It runs the one the initiator asked for. `gate`
/// decides whether `peer` may pull, and is checked before the method is agreed.
///
/// # Errors
///
/// Returns [`SyncError::Timeout`] past `deadline`, [`SyncError::Refused`] when `support` does not
/// allow the method, [`SyncError::PullRefused`] when `gate` refuses `peer`, and an error for a
/// failed step.
pub async fn answer<S: EventStoreBackend>(
    store: &SharedEventStore<S>,
    support: &dyn SyncSupport,
    gate: &PullGate,
    peer: EndpointId,
    mut send: SendStream,
    mut recv: RecvStream,
    deadline: Duration,
    admission: Arc<SyncAdmissionConfig>,
) -> Result<Outcome, SyncError>
where
    SharedEventStore<S>: RangeStore,
{
    answer_inner(
        store,
        support,
        gate,
        peer,
        send,
        recv,
        deadline,
        Some(admission),
    )
    .await
}

/// Answers a raw-header session for explicit compatibility with older peers.
pub async fn answer_legacy<S: EventStoreBackend>(
    store: &SharedEventStore<S>,
    support: &dyn SyncSupport,
    gate: &PullGate,
    peer: EndpointId,
    send: SendStream,
    recv: RecvStream,
    deadline: Duration,
) -> Result<Outcome, SyncError>
where
    SharedEventStore<S>: RangeStore,
{
    answer_inner(store, support, gate, peer, send, recv, deadline, None).await
}

async fn answer_inner<S: EventStoreBackend>(
    store: &SharedEventStore<S>,
    support: &dyn SyncSupport,
    gate: &PullGate,
    peer: EndpointId,
    mut send: SendStream,
    mut recv: RecvStream,
    deadline: Duration,
    admission: Option<Arc<SyncAdmissionConfig>>,
) -> Result<Outcome, SyncError>
where
    SharedEventStore<S>: RangeStore,
{
    let session = async {
        let request: Request = next_message(&mut recv).await?;
        // The pull policy decides before the method is agreed, so a refused peer gets no event.
        if !gate.admits(&peer) {
            send_message(&mut send, &Answer::Refuse).await?;
            finish_stream(&mut send, &mut recv).await;
            return Err(SyncError::PullRefused);
        }
        // A blocked topic tag is not pulled (#2245): the gate's block list
        // is also checked against the requested topic's hash bytes, the
        // form this seam names a topic in. Refused exactly as a pull
        // refusal, before the method is agreed.
        let topic_lookup = gate.topic_tag_lookup(request.topic.as_bytes());
        if let Some(BlockLookup::Indeterminate(failure)) = topic_lookup {
            // Explicit indeterminate-result policy (#8750): this seam
            // fails open, like the gate itself, and logs the failure
            // for the operator instead of treating it as a clean
            // "tag not blocked".
            tracing::warn!(
                "log sync: block-list lookup for the requested topic failed ({}); failing open",
                failure.as_str()
            );
        }
        if topic_lookup == Some(BlockLookup::Blocked) {
            send_message(&mut send, &Answer::Refuse).await?;
            finish_stream(&mut send, &mut recv).await;
            return Err(SyncError::PullRefused);
        }
        if !support.supports(request.method) {
            send_message(&mut send, &Answer::Refuse).await?;
            finish_stream(&mut send, &mut recv).await;
            return Err(SyncError::Refused(request.method));
        }
        if admission.is_some() && request.method != SyncMethod::Log {
            send_message(&mut send, &Answer::Refuse).await?;
            finish_stream(&mut send, &mut recv).await;
            return Err(SyncError::Refused(request.method));
        }
        let admission_session = match (request.method, admission) {
            (SyncMethod::Log, Some(config)) => Some(AdmissionSession {
                inbound_context: config.resolve_context(peer, request.topic)?,
                config,
            }),
            _ => None,
        };
        send_message(&mut send, &Answer::Agree(request.method)).await?;
        run_agreed(
            store,
            request.topic,
            request.method,
            send,
            recv,
            false,
            admission_session,
        )
        .await
    };
    match timeout(deadline, session).await {
        Ok(result) => result,
        Err(_) => Err(SyncError::Timeout(deadline)),
    }
}

/// Runs the method both sides agreed to, on the stream pair the handshake just used.
///
/// The handshake runs on the raw streams, before any `Frames` reader task exists: it is
/// one frame each way, strictly in turn, so no read is ever selected against a write and
/// a cancelled read cannot lose a frame's bytes. `LogSync` does select between reading
/// and writing, so the `Log` arm hands the streams to [`Frames`] (whose own task reads),
/// while the `Range` arm keeps the raw streams: a range session sends and receives at
/// once through its own halves, and reads each frame to its end before answering it.
async fn run_agreed<S: EventStoreBackend>(
    store: &SharedEventStore<S>,
    topic: Hash,
    method: SyncMethod,
    send: SendStream,
    recv: RecvStream,
    initiator: bool,
    admission: Option<AdmissionSession>,
) -> Result<Outcome, SyncError>
where
    SharedEventStore<S>: RangeStore,
{
    match method {
        SyncMethod::Log => {
            let mut frames = Frames::new(send, recv);
            let outcome = run_log_sync(store, topic, &mut frames, admission).await?;
            frames.finish().await;
            Ok(outcome)
        }
        SyncMethod::Range => {
            let (mut send, mut recv) = (send, recv);
            let ranged = run_range_sync(store, &mut send, &mut recv, initiator).await;
            finish_stream(&mut send, &mut recv).await;
            ranged
        }
    }
}

/// Runs one range session under the handshake, on the stream pair the handshake used.
///
/// The store seam is the session's only design choice (#179): the range session takes
/// the store one step at a time through `event_store::sync::RangeStore`, whose
/// [`SharedEventStore`] implementation locks per step and never across an await, so a
/// session never blocks the store's other users behind a network wait. The range sync
/// set is the store's whole set: range sync has no topic subset, so `topic` names the
/// session for the `Log` arm only. The deadline is the caller's, as for `Log`.
async fn run_range_sync<S>(
    store: &SharedEventStore<S>,
    send: &mut SendStream,
    recv: &mut RecvStream,
    initiator: bool,
) -> Result<Outcome, SyncError>
where
    SharedEventStore<S>: RangeStore,
{
    let mut store = store.clone();
    let ranged = id_events::event_store::sync::sync_on_streams(
        &mut store,
        send,
        recv,
        initiator,
        id_events::event_store::range::Params::default(),
        unix_ms(),
    )
    .await
    .map_err(|error| SyncError::Range(format!("{error:#}")))?;
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    Ok(Outcome {
        method: SyncMethod::Range,
        received: Tally {
            accepted: count(ranged.accepted),
            duplicates: count(ranged.duplicates),
            held: count(ranged.waiting),
            refused: count(ranged.refused),
            forks: count(ranged.forks),
            voided: count(ranged.voided),
        },
        metrics: LogSyncMetrics {
            sent_operations: count(ranged.sent),
            received_operations: count(ranged.received),
            ..LogSyncMetrics::default()
        },
    })
}

/// Writes one handshake message as a frame on the raw stream.
async fn send_message<T: Serialize>(send: &mut SendStream, message: &T) -> Result<(), SyncError> {
    let bytes =
        postcard::to_allocvec(message).map_err(|error| SyncError::Frame(error.to_string()))?;
    write_frame(send, &bytes)
        .await
        .map_err(|error| SyncError::Stream(format!("{error:#}")))
}

/// Decodes one postcard message and refuses bytes after its encoding.
fn decode_full_message<T: DeserializeOwned>(frame: &[u8]) -> Result<T, SyncError> {
    let (message, remainder) =
        postcard::take_from_bytes(frame).map_err(|error| SyncError::Frame(error.to_string()))?;
    if !remainder.is_empty() {
        return Err(SyncError::Frame(format!(
            "the postcard payload left {} trailing bytes",
            remainder.len()
        )));
    }
    Ok(message)
}

/// Reads one handshake message from the raw stream. A first frame that does not decode
/// as the expected message is a [`SyncError::Frame`]: the session is refused, never
/// reinterpreted as another protocol.
async fn next_message<T: DeserializeOwned>(recv: &mut RecvStream) -> Result<T, SyncError> {
    let frame = read_frame(recv)
        .await
        .map_err(|error| SyncError::Stream(format!("{error:#}")))?
        .ok_or_else(|| SyncError::Stream("the stream ended during the handshake".to_owned()))?;
    decode_full_message(&frame)
}

/// Ends our side of a raw stream pair, then reads to the peer's end, so nothing sent is
/// cut off by closing the connection. The raw-stream counterpart of [`Frames::finish`].
async fn finish_stream(send: &mut SendStream, recv: &mut RecvStream) {
    let _ = send.finish();
    while let Ok(Some(_frame)) = read_frame(recv).await {}
}

/// Runs `p2panda-sync`'s `LogSync` for the logs of `topic`, on `frames`.
///
/// The logs are the topic's authors on this side, as `TopicStore::resolve` gives them. An author
/// the topic does not name here is sent in full by the other side, and the duplicates are counted.
async fn run_log_sync<S: EventStoreBackend>(
    store: &SharedEventStore<S>,
    topic: Hash,
    frames: &mut Frames,
    admission: Option<AdmissionSession>,
) -> Result<Outcome, SyncError> {
    let logs = store
        .resolve(&topic)
        .await
        .map_err(|error| SyncError::Store(error.to_string()))?;
    // Nothing reads the broadcast events. The sender fails only when no receiver exists, so this
    // receiver is kept alive until the session ends.
    let (events_tx, _events_rx) = broadcast::channel::<LogSyncEvent<ChainExt>>(EVENT_BUFFER);
    let protocol: LogSync<ChainLog, ChainExt, SharedEventStore<S>, LogSyncEvent<ChainExt>> =
        LogSync::new(store.clone(), logs, events_tx);

    // The operations are stored by a worker on a thread that may block, so a write does not hold the
    // runtime. The stream sends each operation to it, and waits when it is full.
    let (arrivals_tx, arrivals_rx) = mpsc::channel::<Arrival>(ARRIVAL_BUFFER);
    let worker = {
        let store = store.clone();
        tokio::task::spawn_blocking(move || ingest_arrivals(&store, arrivals_rx))
    };
    let admitted_tally = Arc::new(Mutex::new(Tally::default()));

    let inbound = stream::unfold(&mut frames.inbound, |rx| async move {
        let item = rx.recv().await?;
        Some((item, rx))
    });
    let mut inbound = Box::pin(inbound.then(|frame| {
        let arrivals = &arrivals_tx;
        let admission = admission.clone();
        let admitted_tally = Arc::clone(&admitted_tally);
        let store = store.clone();
        async move {
            let frame = frame.map_err(SyncError::Stream)?;
            let message: LogSyncMessage<ChainLog> = decode_full_message(&frame)?;
            let message = match message {
                LogSyncMessage::Operation((header, body)) => {
                    if let Some(session) = &admission {
                        let carrier_bytes = body.as_deref().ok_or_else(|| {
                            SyncError::Frame(
                                "an unsigned LogSync operation arrived in an admitted session"
                                    .to_owned(),
                            )
                        })?;
                        let envelope = Envelope::decode(carrier_bytes)
                            .map_err(|error| SyncError::Frame(error.to_string()))?;
                        if envelope.payload != header {
                            return Err(SyncError::Frame(
                                "the signed carrier payload does not match the LogSync header"
                                    .to_owned(),
                            ));
                        }
                        let event_id = id_store::chain::decode(&envelope.payload)
                            .map_err(|error| SyncError::Frame(error.to_string()))?
                            .id;
                        let operation_id = sync_operation_id(&envelope)?;
                        let config = Arc::clone(&session.config);
                        let context = session.inbound_context.clone();
                        let store_for_admission = store.clone();
                        let (outcome, replay_present) = tokio::task::spawn_blocking(move || {
                            let outcome = config
                                .admission
                                .admit_shared(
                                    &store_for_admission,
                                    operation_id,
                                    &envelope,
                                    &context,
                                    unix_ms(),
                                )
                                .map_err(|error| SyncError::Frame(error.to_string()))?;
                            let replay_present = if matches!(
                                &outcome,
                                SyncAdmissionOutcome::AlreadyCommitted { .. }
                            ) {
                                let readback = store_for_admission
                                    .read(|event_store| Ok(event_store.event_by_id(&event_id)))
                                    .map_err(|error| SyncError::Store(error.to_string()))?
                                    .map_err(|error| SyncError::Store(error.to_string()))?;
                                readback.is_some()
                            } else {
                                true
                            };
                            Ok::<_, SyncError>((outcome, replay_present))
                        })
                        .await
                        .map_err(|error| SyncError::Store(error.to_string()))??;
                        if matches!(
                            &outcome,
                            SyncAdmissionOutcome::AlreadyCommitted { .. }
                        ) && !replay_present
                        {
                            tracing::warn!(
                                "log sync: admission ledger reports a committed carrier, but its event is absent from the store; counting a refusal"
                            );
                        }
                        {
                            let mut tally = admitted_tally.lock().map_err(|_poisoned| {
                                SyncError::Store("the admission tally is poisoned".to_owned())
                            })?;
                            match outcome {
                                SyncAdmissionOutcome::Committed { ingest, .. } => {
                                    tally.record(&ingest);
                                }
                                SyncAdmissionOutcome::AlreadyCommitted { .. } => {
                                    if replay_present {
                                        tally.duplicates += 1;
                                    } else {
                                        tally.refused += 1;
                                    }
                                }
                            }
                        }
                        LogSyncMessage::Operation((header, None))
                    } else {
                        // Legacy compatibility mode has no admission context; operation bodies
                        // are refused instead of being treated as stored event bodies.
                        let arrival = if body.is_some() {
                            Arrival::Refused
                        } else {
                            Arrival::Header(header.clone())
                        };
                        arrivals.send(arrival).await.map_err(|_closed| {
                            SyncError::Store("the ingest worker stopped".to_owned())
                        })?;
                        LogSyncMessage::Operation((header, body))
                    }
                }
                message => message,
            };
            Ok::<_, SyncError>(message)
        }
    }));
    let mut outbound = Box::pin(sink::unfold(
        (&mut frames.send, admission.clone()),
        |(send, admission), message: LogSyncMessage<ChainLog>| async move {
            let message = match (&admission, message) {
                (Some(session), LogSyncMessage::Operation((header, _body))) => {
                    let carrier = session
                        .config
                        .sign_carrier(&header)?
                        .canonical_bytes()
                        .map_err(|error| SyncError::Frame(error.to_string()))?;
                    LogSyncMessage::Operation((header, Some(carrier)))
                }
                (_admission, message) => message,
            };
            let bytes = postcard::to_allocvec(&message)
                .map_err(|error| SyncError::Frame(error.to_string()))?;
            write_frame(&mut *send, &bytes)
                .await
                .map_err(|error| SyncError::Stream(format!("{error:#}")))?;
            Ok::<_, SyncError>((send, admission))
        },
    ));

    let result = protocol.run(&mut outbound, &mut inbound).await;
    // The streams hold the sender. Release them, then the worker ends once it has stored the rest.
    drop((outbound, inbound));
    drop(arrivals_tx);
    let stored = worker
        .await
        .map_err(|error| SyncError::Store(error.to_string()))?;
    // A store error ends the worker, and the stream then fails too. The store's error is the cause.
    let stored_tally = stored?;
    let tally = match admission {
        Some(_) => admitted_tally
            .lock()
            .map_err(|_poisoned| SyncError::Store("the admission tally is poisoned".to_owned()))?
            .to_owned(),
        None => stored_tally,
    };
    let (_dedup, metrics) = result.map_err(|error| SyncError::LogSync(error.to_string()))?;
    Ok(Outcome {
        method: SyncMethod::Log,
        received: tally,
        metrics,
    })
}

/// One thing the stream hands the ingest worker.
enum Arrival {
    /// An operation's header, to verify and store.
    Header(Vec<u8>),
    /// An operation with a body. It is refused, and counted.
    Refused,
}

/// Stores a session's arrivals, in order, on a thread that may block. The worker takes what has
/// arrived, up to [`INGEST_BATCH`] operations, and stores it in one write transaction, so the
/// session pays one commit, and one fsync, per batch rather than per operation. It returns the
/// tally once the stream has closed.
///
/// # Errors
///
/// Returns [`SyncError::Store`] for the first batch the store refuses. Nothing of that batch is
/// stored, and the arrivals after it are not read.
fn ingest_arrivals<S: EventStoreBackend>(
    store: &SharedEventStore<S>,
    mut arrivals: mpsc::Receiver<Arrival>,
) -> Result<Tally, SyncError> {
    let mut tally = Tally::default();
    while let Some(first) = arrivals.blocking_recv() {
        let mut batch: Vec<Vec<u8>> = Vec::new();
        for arrival in collect_batch(first, &mut arrivals, BATCH_GRACE) {
            match arrival {
                Arrival::Header(bytes) => batch.push(bytes),
                Arrival::Refused => tally.refused += 1,
            }
        }
        if batch.is_empty() {
            continue;
        }
        let outcomes = store
            .ingest_batch(&batch, unix_ms())
            .map_err(|error| SyncError::Store(error.to_string()))?;
        for outcome in &outcomes {
            tally.record(outcome);
        }
    }
    Ok(tally)
}

/// Stable per-envelope operation identity for retries of the same signed carrier.
fn sync_operation_id(envelope: &Envelope) -> Result<OperationId, SyncError> {
    let canonical = envelope
        .canonical_bytes()
        .map_err(|error| SyncError::Frame(error.to_string()))?;
    OperationId::new(format!("log-sync-{}", blake3::hash(&canonical).to_hex()))
        .map_err(|error| SyncError::Frame(error.to_string()))
}

/// Collects one batch of arrivals, starting from `first`. The batch holds at most
/// [`INGEST_BATCH`] headers and at most [`BATCH_MAX_ARRIVALS`] arrivals in total, refusals
/// included, so a refused stream cannot hold the batch open (see [`BATCH_MAX_ARRIVALS`]).
/// Everything already queued is taken at once; then, while the batch is not full, the worker
/// waits out an idle `grace` for more arrivals before giving up on the batch — each
/// arrival restarts the wait — so arrivals paced by the stream still land in the same write
/// transaction, however long their run spans. The wait ends early when the stream
/// closes (every sender dropped), so a session's last, partial batch is not held back.
///
/// The production caller passes [`BATCH_GRACE`]. The grace is a parameter so the tests can
/// inject one their pacing cannot race: 5 ms against arrivals paced every 2 ms is a margin
/// a loaded scheduler breaks, which made these tests a coin flip on the build machine
/// (#3199). The production tuning is unchanged.
fn collect_batch(
    first: Arrival,
    arrivals: &mut mpsc::Receiver<Arrival>,
    grace: Duration,
) -> Vec<Arrival> {
    use tokio::sync::mpsc::error::TryRecvError;

    let mut batch = Vec::new();
    let mut headers = 0_usize;
    let mut next = Some(first);
    let mut grace_end = None;
    while let Some(arrival) = next {
        if matches!(arrival, Arrival::Header(_)) {
            headers += 1;
        }
        batch.push(arrival);
        if headers >= INGEST_BATCH || batch.len() >= BATCH_MAX_ARRIVALS {
            break;
        }
        next = loop {
            match arrivals.try_recv() {
                Ok(arrival) => {
                    // The grace is an idle wait: an arrival restarts it, so a stream that
                    // keeps arriving inside the grace keeps sharing this batch, however
                    // long the whole run spans.
                    grace_end = None;
                    break Some(arrival);
                }
                Err(TryRecvError::Disconnected) => break None,
                Err(TryRecvError::Empty) => {
                    let end = *grace_end.get_or_insert_with(|| std::time::Instant::now() + grace);
                    if std::time::Instant::now() >= end {
                        break None;
                    }
                    std::thread::sleep(BATCH_POLL);
                }
            }
        };
    }
    batch
}

/// One stream pair. A task of its own reads the receive half and forwards whole frames over a
/// channel, so a read is never cancelled midway, whatever the caller selects over.
struct Frames {
    send: SendStream,
    inbound: mpsc::Receiver<Result<Vec<u8>, String>>,
    reader: JoinHandle<()>,
}

impl Frames {
    fn new(send: SendStream, mut recv: RecvStream) -> Self {
        let (tx, inbound) = mpsc::channel(8);
        let reader = tokio::spawn(async move {
            loop {
                let frame = match read_frame(&mut recv).await {
                    Ok(Some(frame)) => Ok(frame),
                    // The peer finished its side. Dropping `tx` ends the inbound stream.
                    Ok(None) => break,
                    Err(error) => Err(format!("{error:#}")),
                };
                let failed = frame.is_err();
                if tx.send(frame).await.is_err() || failed {
                    break;
                }
            }
        });
        Self {
            send,
            inbound,
            reader,
        }
    }

    /// Ends our side, then waits for the peer's end, so that nothing sent is cut off by closing the
    /// connection. This runs after `LogSync` has finished on both sides, so everything each side needs
    /// has already arrived. A read error here is the peer closing the connection, which is not a
    /// failure of the session.
    async fn finish(mut self) {
        let _ = self.send.finish();
        while let Some(frame) = self.inbound.recv().await {
            if frame.is_err() {
                break;
            }
        }
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

/// Fixtures for the sync-session tests: a folded world reduced to the
/// membership set the pull gate actually reads, and an operator block
/// list with fixed rows.
///
/// Step 3b of the crate split (#4406): these are the same fixtures the
/// facade's `pull_policy::testing` provided, re-based on the
/// `WorldAccess` trait the gate checks (id-events) — a members set is
/// the whole of what the gate can observe, so the sessions under test
/// behave identically.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod testing {
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    use iroh_base::{EndpointId, SecretKey};

    use id_events::pull_policy::{PullGate, PullPolicy};
    use id_events::world_access::WorldAccess;
    use id_store::event_types::{BlockKind, BlockList};

    /// The world every fixture names.
    pub(crate) const WORLD: &str = "docs";

    /// The identity with byte `n` repeated, so a test knows the endpoint ID before it dials.
    pub(crate) fn key(n: u8) -> SecretKey {
        SecretKey::from_bytes(&[n; 32])
    }

    /// Membership that a test can change between two checks, as a removal changes the fold.
    #[derive(Debug)]
    pub(crate) struct Live(Mutex<HashSet<[u8; 32]>>);

    impl Live {
        /// Replaces the membership, as the fold of a newer log does.
        pub(crate) fn set(&self, folded: Self) {
            *self.0.lock().expect("the fixture lock is not poisoned") = folded
                .0
                .into_inner()
                .expect("the fixture lock is not poisoned");
        }
    }

    impl WorldAccess for Live {
        fn is_current_member(&self, _world: &str, requester: &EndpointId) -> bool {
            self.0
                .lock()
                .is_ok_and(|members| members.contains(requester.as_bytes()))
        }

        fn worlds_referencing(&self, _hash: &iroh_blobs::Hash) -> Vec<String> {
            Vec::new()
        }
    }

    /// The folded `docs` world, founded by `founder`, which adds `member` as a reader and, when
    /// `removed`, removes them again. Reduced to the membership set the gate reads.
    pub(crate) fn docs_world(founder: EndpointId, member: EndpointId, removed: bool) -> Live {
        let mut members = HashSet::from([*founder.as_bytes(), *member.as_bytes()]);
        if removed {
            members.remove(member.as_bytes());
        }
        Live(Mutex::new(members))
    }

    /// `folded` as shared membership that a gate can hold.
    pub(crate) fn live(folded: Live) -> Arc<Live> {
        Arc::new(folded)
    }

    /// An operator block list with fixed rows, for the gate tests and the
    /// session tests: the peers and topic tags it names are blocked, and
    /// nothing else is.
    #[derive(Debug, Default)]
    pub(crate) struct StubBlocks {
        /// Blocked endpoint keys.
        pub peers: HashSet<[u8; 32]>,
        /// Blocked topic tags, as raw bytes.
        pub topics: HashSet<Vec<u8>>,
        /// Blocked IPs, in the text form `BlockList::ip_blocked`
        /// formats them in.
        pub ips: HashSet<String>,
    }

    impl BlockList for StubBlocks {
        fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
            match kind {
                BlockKind::PeerKey => {
                    <[u8; 32]>::try_from(value).is_ok_and(|key| self.peers.contains(&key))
                }
                BlockKind::TopicTag => self.topics.iter().any(|t| t == value),
                BlockKind::Ip => {
                    std::str::from_utf8(value).is_ok_and(|text| self.ips.contains(text))
                }
            }
        }
    }

    /// A stub block list naming `peers` by key and `topics` by tag.
    pub(crate) fn stub_blocks(peers: &[[u8; 32]], topics: &[&str]) -> Arc<StubBlocks> {
        Arc::new(StubBlocks {
            peers: peers.iter().copied().collect(),
            topics: topics.iter().map(|t| t.as_bytes().to_vec()).collect(),
            ips: HashSet::new(),
        })
    }

    /// An open gate over the fixture world. It never reads membership.
    pub(crate) fn open_gate() -> PullGate {
        PullGate::new(
            PullPolicy::Open,
            WORLD,
            live(docs_world(key(0).public(), key(0).public(), false)),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    /// The tests run against the concrete store, as the facade's alias
    /// did before step 3b made the sessions generic over the backend.
    type SharedEventStore = id_store::store_traits::SharedEventStore<EventStore>;

    use iroh::endpoint::{Connection, RelayMode, presets};
    use iroh::protocol::Router;
    use p2panda_core::{SeqNum, SigningKey};
    use proptest::prelude::*;

    use super::*;
    use crate::federation::slices::b02_key_revocation::RevocationRegistry;
    use id_core::admission_gate::{
        AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy, ScopeBindingAuthorizer,
        StaticSignerDirectory,
    };
    use id_core::sync_method::{Estimate, LogAndRange, LogSyncOnly};
    use id_core::waiting::WaitingLimits;
    use id_events::event_store::EventStore;
    use id_events::pull_policy::{PullGate, PullPolicy};
    use id_store::admission::{
        AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, Reauthorizer,
    };
    use id_store::chain::{Event, sign};
    use iroh_base::SecretKey;

    // Keep test sessions aligned with production; CI can run the bulk page-transfer test under
    // substantially more contention than a focused local invocation.
    const DEADLINE: Duration = SESSION_DEADLINE;

    /// The bulk page-transfer test moves 210 events (three chains of 70) across four 64-event
    /// pages, so its session does several times the work the production deadline is sized for.
    /// Unloaded it takes ~39 s against `SESSION_DEADLINE` — 1.5x headroom — and under heavy
    /// parallel load (load average ~30-43) the session once got no scheduler time at all before
    /// the deadline expired, failing the test with zero events accepted (#4057). Scale the
    /// deadline to this test's work instead of the machine's mood: 3x production leaves ~4.6x
    /// headroom over the unloaded runtime, and a genuine hang still fails the test in minutes.
    const BULK_DEADLINE: Duration = Duration::from_secs(SESSION_DEADLINE.as_secs() * 3);

    fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }

    fn group(n: u8) -> Hash {
        Hash::digest([n])
    }

    /// No chains and no sync yet: `LogSync`, by the rule.
    fn bootstrap() -> Estimate {
        Estimate {
            chains: 0,
            difference: 0,
            last_completed_sync_ms: None,
        }
    }

    /// The first `count` events of `signer`'s chain, all in `group`, each naming the one before.
    fn chain_of(signer: &SigningKey, count: SeqNum, group: Hash) -> Vec<Event> {
        let mut events: Vec<Event> = Vec::new();
        for seq in 0..count {
            let backlink = events.last().map(|event| event.id);
            let ext = ChainExt {
                kind: "message".to_owned(),
                group: Some(group),
                after: Vec::new(),
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            };
            events.push(sign(signer, seq, backlink, None, ext).unwrap());
        }
        events
    }

    fn open() -> (tempfile::TempDir, SharedEventStore) {
        open_with_limits(WaitingLimits::default())
    }

    fn open_with_limits(limits: WaitingLimits) -> (tempfile::TempDir, SharedEventStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), limits, 0).unwrap();
        (dir, SharedEventStore::new(store))
    }

    fn ingest_all(store: &SharedEventStore, events: &[Event]) {
        for event in events {
            let outcome = store.ingest(&event.bytes, None, 0).unwrap();
            assert!(
                matches!(outcome, Ingest::Accepted { .. }),
                "expected an accepted event, got {outcome:?}"
            );
        }
    }

    /// The bytes of every position `0..=max_seq` of each author, as the store applies them. `None`
    /// is an unapplied position.
    fn applied(
        store: &SharedEventStore,
        authors: &[&SigningKey],
        max_seq: SeqNum,
    ) -> Vec<Option<Vec<u8>>> {
        let mut positions = Vec::new();
        for author in authors {
            for seq in 0..=max_seq {
                let who = *author.verifying_key().as_bytes();
                let bytes = store
                    .read(|s| Ok(s.event(&who, seq)?.map(|event| event.bytes)))
                    .unwrap();
                positions.push(bytes);
            }
        }
        positions
    }

    async fn endpoint() -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap()
    }

    /// As [`endpoint`], under `key`, so a test knows the identity before it dials.
    async fn endpoint_as(key: SecretKey) -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .secret_key(key)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap()
    }

    struct AllowReauthorizer;

    impl Reauthorizer for AllowReauthorizer {
        fn policy_epoch(&self) -> u64 {
            0
        }

        fn reauthorize(
            &self,
            _receipt: &AdmissionReceipt,
            _context: &AdmissionContext,
        ) -> Result<(), AdmissionRejection> {
            Ok(())
        }
    }

    fn admitted_config(
        local_signer_id: &str,
        local_seed: u8,
        remote: EndpointId,
        remote_signer_id: &'static str,
        remote_seed: u8,
        topic: Hash,
    ) -> Arc<SyncAdmissionConfig> {
        admitted_config_with_remote_scope(
            local_signer_id,
            local_seed,
            remote,
            remote_signer_id,
            remote_seed,
            topic,
            topic.to_string(),
        )
    }

    fn admitted_config_with_remote_scope(
        local_signer_id: &str,
        local_seed: u8,
        remote: EndpointId,
        remote_signer_id: &'static str,
        remote_seed: u8,
        topic: Hash,
        remote_scope: String,
    ) -> Arc<SyncAdmissionConfig> {
        let local_key = ed25519_dalek::SigningKey::from_bytes(&[local_seed; 32]);
        let remote_key = ed25519_dalek::SigningKey::from_bytes(&[remote_seed; 32]);
        let mut directory = StaticSignerDirectory::new();
        directory.register(local_signer_id, local_key.verifying_key().to_bytes());
        directory.register(remote_signer_id, remote_key.verifying_key().to_bytes());
        let gate = AdmissionGate::new(
            GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
            directory,
            ScopeBindingAuthorizer,
        );
        let pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(AllowReauthorizer),
            Arc::new(MemoryOperationLedger::new()),
            Arc::new(MemoryOutboxJournal::new()),
        );
        let admission = Arc::new(SyncAdmission::new(
            pipeline,
            Arc::new(Mutex::new(RevocationRegistry::new())),
        ));
        let local_context =
            AdmissionContext::new(local_signer_id, topic.to_string(), "admission:write").unwrap();
        let remote_context =
            AdmissionContext::new(remote_signer_id, remote_scope, "admission:write").unwrap();
        let context_resolver = Arc::new(move |peer, requested_topic| {
            if peer == remote && requested_topic == topic {
                Ok(remote_context.clone())
            } else {
                Err("no admission context for this authenticated peer and topic".to_owned())
            }
        });
        Arc::new(SyncAdmissionConfig::new(
            admission,
            local_key,
            local_context,
            context_resolver,
        ))
    }

    /// `ep`'s address on its loopback sockets, so a peer dials it without a relay or discovery.
    fn loopback(ep: &Endpoint) -> EndpointAddr {
        EndpointAddr::from_parts(
            ep.id(),
            ep.bound_sockets().iter().map(|addr| {
                let ip = if addr.ip().is_unspecified() {
                    Ipv4Addr::LOCALHOST.into()
                } else {
                    addr.ip()
                };
                iroh::TransportAddr::Ip(SocketAddr::new(ip, addr.port()))
            }),
        )
    }

    /// The responder: the production [`answer`], with each session's result sent to the test.
    #[derive(Debug)]
    struct Capture {
        store: SharedEventStore,
        support: Arc<dyn SyncSupport>,
        gate: PullGate,
        admission: Option<Arc<SyncAdmissionConfig>>,
        results: mpsc::UnboundedSender<Result<Outcome, SyncError>>,
        deadline: Duration,
    }

    impl ProtocolHandler for Capture {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            while let Ok((send, recv)) = conn.accept_bi().await {
                let result = answer_inner(
                    &self.store,
                    self.support.as_ref(),
                    &self.gate,
                    conn.remote_id(),
                    send,
                    recv,
                    self.deadline,
                    self.admission.clone(),
                )
                .await;
                let _ = self.results.send(result);
            }
            Ok(())
        }
    }

    /// Serves `store` on loopback, to every peer. The receiver gets the responder's result for
    /// each session.
    async fn responder(
        store: &SharedEventStore,
    ) -> (
        Endpoint,
        Router,
        mpsc::UnboundedReceiver<Result<Outcome, SyncError>>,
    ) {
        responder_gated(store, testing::open_gate()).await
    }

    /// Serves `store` on loopback with both sides of each session bounded by `deadline`. Only the
    /// bulk page-transfer test needs this: it outruns [`DEADLINE`] under suite-wide contention
    /// (#4057), so it scales the deadline to its own work size.
    async fn responder_with_deadline(
        store: &SharedEventStore,
        deadline: Duration,
    ) -> (
        Endpoint,
        Router,
        mpsc::UnboundedReceiver<Result<Outcome, SyncError>>,
    ) {
        let ep = endpoint().await;
        let (results, rx) = mpsc::unbounded_channel();
        let handler = Capture {
            store: store.clone(),
            support: Arc::new(LogSyncOnly),
            gate: testing::open_gate(),
            admission: None,
            results,
            deadline,
        };
        let router = Router::builder(ep.clone())
            .accept(SYNC_ALPN, handler)
            .spawn();
        (ep, router, rx)
    }

    /// Serves `store` on loopback under `gate`.
    async fn responder_gated(
        store: &SharedEventStore,
        gate: PullGate,
    ) -> (
        Endpoint,
        Router,
        mpsc::UnboundedReceiver<Result<Outcome, SyncError>>,
    ) {
        let ep = endpoint().await;
        let (results, rx) = mpsc::unbounded_channel();
        let handler = Capture {
            store: store.clone(),
            support: Arc::new(LogSyncOnly),
            gate,
            admission: None,
            results,
            deadline: DEADLINE,
        };
        let router = Router::builder(ep.clone())
            .accept(SYNC_ALPN, handler)
            .spawn();
        (ep, router, rx)
    }

    /// Serves `store` on loopback, running the methods `support` allows, to every peer.
    async fn responder_support(
        store: &SharedEventStore,
        support: Arc<dyn SyncSupport>,
    ) -> (
        Endpoint,
        Router,
        mpsc::UnboundedReceiver<Result<Outcome, SyncError>>,
    ) {
        let ep = endpoint().await;
        let (results, rx) = mpsc::unbounded_channel();
        let handler = Capture {
            store: store.clone(),
            support,
            gate: testing::open_gate(),
            admission: None,
            results,
            deadline: DEADLINE,
        };
        let router = Router::builder(ep.clone())
            .accept(SYNC_ALPN, handler)
            .spawn();
        (ep, router, rx)
    }

    async fn responder_admitted(
        store: &SharedEventStore,
        admission: Arc<SyncAdmissionConfig>,
    ) -> (
        Endpoint,
        Router,
        mpsc::UnboundedReceiver<Result<Outcome, SyncError>>,
    ) {
        let ep = endpoint().await;
        let (results, rx) = mpsc::unbounded_channel();
        let handler = Capture {
            store: store.clone(),
            support: Arc::new(LogSyncOnly),
            gate: testing::open_gate(),
            admission: Some(admission),
            results,
            deadline: DEADLINE,
        };
        let router = Router::builder(ep.clone())
            .accept(SYNC_ALPN_V2, handler)
            .spawn();
        (ep, router, rx)
    }

    #[tokio::test]
    async fn test_two_stores_end_equal_after_one_session_with_no_duplicates() {
        let topic = group(1);
        let (alice, bob, carol) = (key(1), key(2), key(3));
        let alice_events = chain_of(&alice, 5, topic);
        let bob_events = chain_of(&bob, 3, topic);
        let carol_events = chain_of(&carol, 5, topic);
        let (_da, store_a) = open();
        let (_db, store_b) = open();
        // A has alice and bob. B has the first three of alice, which A also has, and carol.
        ingest_all(&store_a, &alice_events);
        ingest_all(&store_a, &bob_events);
        ingest_all(&store_b, &alice_events[..3]);
        ingest_all(&store_b, &carol_events);

        let (server, _router, mut results) = responder(&store_a).await;
        let client = endpoint().await;
        let outcome = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap();
        let answered = results.recv().await.unwrap().unwrap();

        assert_eq!(outcome.method, SyncMethod::Log);
        assert_eq!(answered.method, SyncMethod::Log, "both sides ran LogSync");
        // B lacked alice 3 and 4, and bob 0 to 2. A lacked carol 0 to 4.
        assert_eq!(outcome.received.accepted, 5);
        assert_eq!(answered.received.accepted, 5);
        assert_eq!(outcome.received.duplicates, 0, "no event is inserted twice");
        assert_eq!(
            answered.received.duplicates, 0,
            "no event is inserted twice"
        );
        assert_eq!(outcome.received.refused + answered.received.refused, 0);
        assert_eq!(outcome.metrics.sent_operations, 5, "B sent carol 0 to 4");

        let all = [&alice, &bob, &carol];
        let (a_state, b_state) = (applied(&store_a, &all, 4), applied(&store_b, &all, 4));
        assert_eq!(a_state, b_state, "both stores hold the same applied events");
        // Alice 0 to 4, bob 0 to 2, and carol 0 to 4: thirteen events. Bob 3 and 4 do not exist.
        assert_eq!(
            a_state.iter().flatten().count(),
            13,
            "the union is complete"
        );
        store_a.check_invariants().unwrap();
        store_b.check_invariants().unwrap();

        // A second session finds nothing to send, and inserts nothing.
        let again = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap();
        let again_answered = results.recv().await.unwrap().unwrap();
        assert_eq!(again.received, Tally::default());
        assert_eq!(again_answered.received, Tally::default());
        assert_eq!(again.metrics.sent_operations, 0);
    }

    /// #2414, mirrored for the log sync tally: a range session under the
    /// LogSync protocol counts an arrival it stores but does not apply as
    /// voided. The shape matches the event store range test: a content event
    /// naming a voided group operation, by an author who is not a member of
    /// the group at that position, is kept without applying.
    #[tokio::test]
    async fn test_a_range_session_counts_a_stored_but_unapplied_arrival_as_voided() {
        use id_core::membership::AuthId;
        use id_core::membership::body::encode_body;
        use p2panda_auth::Access;
        use p2panda_auth::group::{GroupAction, GroupMember};

        fn gauth(who: u8) -> AuthId {
            AuthId::Key(*key(who).verifying_key().as_bytes())
        }
        fn ext(group: Option<Hash>, after: Vec<Hash>, kind: &str) -> ChainExt {
            ChainExt {
                kind: kind.to_owned(),
                group,
                after,
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            }
        }
        let create_body = encode_body(&GroupAction::Create {
            initial_members: [b'A', b'B', b'C']
                .iter()
                .map(|who| (GroupMember::Individual(gauth(*who)), Access::manage()))
                .collect(),
        })
        .unwrap();
        let create = sign(
            &key(b'A'),
            0,
            None,
            Some(&create_body),
            ext(None, Vec::new(), "group.op"),
        )
        .unwrap();
        let grp = create.id;
        let op_body = encode_body(&GroupAction::Add {
            member: GroupMember::Individual(gauth(b'E')),
            access: Access::manage(),
        })
        .unwrap();
        let op = sign(
            &key(b'D'),
            0,
            None,
            Some(&op_body),
            ext(Some(grp), vec![grp], "group.op"),
        )
        .unwrap();
        let target = sign(
            &key(b'D'),
            1,
            Some(op.id),
            None,
            ext(Some(grp), vec![op.id], "message"),
        )
        .unwrap();

        let (_da, store_a) = open();
        let (_db, store_b) = open();
        for store in [&store_a, &store_b] {
            let created = store.ingest(&create.bytes, Some(&create_body), 0).unwrap();
            assert!(matches!(created, Ingest::Accepted { .. }), "{created:?}");
            let voided = store.ingest(&op.bytes, Some(&op_body), 0).unwrap();
            assert!(matches!(voided, Ingest::Voided { .. }), "{voided:?}");
        }
        let held = store_a.ingest(&target.bytes, None, 0).unwrap();
        assert!(matches!(held, Ingest::Voided { .. }), "{held:?}");

        let (server, _router, mut results) =
            responder_support(&store_a, Arc::new(LogAndRange)).await;
        let client = endpoint().await;
        // Synced before, with no difference: the rule picks range.
        let synced = Estimate {
            chains: 1,
            difference: 0,
            last_completed_sync_ms: Some(1),
        };
        assert_eq!(choose(&synced), SyncMethod::Range);
        let outcome = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            group(9),
            &synced,
            DEADLINE,
        )
        .await
        .unwrap();
        let answered = results.recv().await.unwrap().unwrap();

        assert_eq!(outcome.method, SyncMethod::Range);
        assert_eq!(answered.method, SyncMethod::Range);
        assert_eq!(
            outcome.received.voided, 1,
            "B stores the target without applying it: {:?}",
            outcome.received
        );
        assert_eq!(outcome.received.accepted, 0, "{:?}", outcome.received);
        assert_eq!(outcome.received.refused, 0, "{:?}", outcome.received);
        assert_eq!(answered.received.voided, 0, "{:?}", answered.received);
    }

    /// Issue #1302: on a failed bulk session, read the responder's own
    /// session result (bounded, so a still-running responder cannot hang
    /// the test) and render it next to the client's error. `SyncError`
    /// rendering distinguishes the verdicts for #241: a responder
    /// `Timeout` means its session deadline dropped it; a transport
    /// error on both sides points at the connection itself.
    async fn drain_responder_result(
        results: &mut mpsc::UnboundedReceiver<Result<Outcome, SyncError>>,
    ) -> String {
        match tokio::time::timeout(std::time::Duration::from_secs(10), results.recv()).await {
            Ok(Some(Ok(outcome))) => format!("Ok(received={:?})", outcome.received),
            Ok(Some(Err(error))) => format!("Err({error:#})"),
            Ok(None) => "channel closed without a result".to_owned(),
            Err(_) => "no result within 10s of the client error".to_owned(),
        }
    }

    #[tokio::test]
    async fn test_a_bulk_session_moves_every_event_across_pages() {
        let topic = group(2);
        let authors = [key(4), key(5), key(6)];
        // 70 events an author is more than one page of 64, so the stream crosses a page boundary.
        let events: Vec<Vec<Event>> = authors.iter().map(|who| chain_of(who, 70, topic)).collect();
        let (_da, store_a) = open();
        let (_db, store_b) = open();
        for chain in &events {
            ingest_all(&store_a, chain);
        }

        // Under full-suite load a loopback session can be reset by the peer
        // mid-stream (issue #188). Sync is idempotent, so retry with a fresh
        // session and assert the converged state of the successful one.
        let mut attempt = 0;
        let (outcome, answered) = loop {
            attempt += 1;
            let (server, router, mut results) =
                responder_with_deadline(&store_a, BULK_DEADLINE).await;
            let client = endpoint().await;
            match sync_with_legacy(
                &client,
                loopback(&server),
                &store_b,
                topic,
                &bootstrap(),
                BULK_DEADLINE,
            )
            .await
            {
                Ok(outcome) => {
                    let answered = results.recv().await.unwrap().unwrap();
                    client.close().await;
                    router.shutdown().await.unwrap();
                    break (outcome, answered);
                }
                Err(error) if attempt < 3 => {
                    // Issue #1302: the responder's own session result is the
                    // decisive evidence for a mid-stream reset (#241) — drain
                    // it before shutting anything down, next to the client's
                    // error. Closing the client first is what makes the
                    // responder's `answer` return promptly on this path.
                    client.close().await;
                    let responder = drain_responder_result(&mut results).await;
                    eprintln!(
                        "retrying the bulk session after a transport error: {error:#}\n\
                         responder session result: {responder}"
                    );
                    let _ = router.shutdown().await;
                }
                Err(error) => {
                    client.close().await;
                    let responder = drain_responder_result(&mut results).await;
                    panic!(
                        "bulk session failed after {attempt} attempts: {error:#}\n\
                         responder session result: {responder}"
                    );
                }
            }
        };

        assert_eq!(outcome.received.accepted, 210);
        assert_eq!(outcome.received.duplicates, 0);
        assert_eq!(outcome.received.refused, 0);
        let _ = answered;
        let refs: Vec<&SigningKey> = authors.iter().collect();
        assert_eq!(applied(&store_a, &refs, 69), applied(&store_b, &refs, 69));
        store_b.check_invariants().unwrap();
    }

    /// The grace the batch-collection tests inject into [`collect_batch`]: fifty times the
    /// production [`BATCH_GRACE`], so no plausible scheduler hiccup on a loaded build
    /// machine can split a batch the pacing means to keep whole (#3199). The pacing itself
    /// stays at the production-like 2 ms, and the grace-restart test below runs long enough
    /// that the whole run still spans far longer than this grace.
    const TEST_GRACE: Duration = Duration::from_millis(250);

    /// Arrivals paced a few milliseconds apart — as a bulk stream paces them — still land in
    /// one batch, so the session pays one write transaction for them, not one per operation.
    #[test]
    fn test_batch_collection_coalesces_paced_arrivals() {
        let (tx, mut rx) = mpsc::channel::<Arrival>(16);
        let pacer = std::thread::spawn(move || {
            for n in 0..3_u8 {
                tx.try_send(Arrival::Header(vec![n])).unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        // The first arrival, however it gets here, starts the batch.
        let first = rx.blocking_recv().expect("the pacer went away");
        let batch = collect_batch(first, &mut rx, TEST_GRACE);
        pacer.join().unwrap();

        assert_eq!(batch.len(), 3, "paced arrivals share one batch");
        assert!(
            batch
                .iter()
                .all(|arrival| matches!(arrival, Arrival::Header(_)))
        );
    }

    /// The grace is an idle wait, not a total window: arrivals that keep coming, each within
    /// the grace of the one before, share one batch even when the whole run spans far longer
    /// than [`BATCH_GRACE`]. A pacing peer must not be cut back to one transaction per
    /// operation just because its stream outlasts the first grace window.
    #[test]
    fn test_batch_collection_grace_restarts_on_each_arrival() {
        // Paced every 2 ms, the run spans ~400 ms — far longer than the injected grace —
        // so it still proves the grace is an idle wait that each arrival restarts, not a
        // total window that would cut the run at the first grace expiry.
        const PACED: usize = 200;
        let (tx, mut rx) = mpsc::channel::<Arrival>(PACED + 16);
        let pacer = std::thread::spawn(move || {
            for n in 0..PACED {
                tx.try_send(Arrival::Header(vec![n as u8])).unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        let first = rx.blocking_recv().expect("the pacer went away");
        let batch = collect_batch(first, &mut rx, TEST_GRACE);
        pacer.join().unwrap();

        assert_eq!(
            batch.len(),
            PACED,
            "arrivals each inside the grace of the previous one share one batch"
        );
    }

    /// A lone arrival is committed after the grace, not held for a full batch that may never
    /// come: a small session's last batch is not delayed.
    #[test]
    fn test_batch_collection_releases_a_lone_arrival() {
        let (tx, mut rx) = mpsc::channel::<Arrival>(16);
        tx.try_send(Arrival::Header(vec![7])).unwrap();
        let first = rx.try_recv().unwrap();
        let started = std::time::Instant::now();
        let batch = collect_batch(first, &mut rx, BATCH_GRACE);

        assert_eq!(batch.len(), 1);
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "a lone arrival waits out the grace only, took {:?}",
            started.elapsed()
        );
    }

    /// A full batch is capped at [`INGEST_BATCH`] headers, however much is queued behind it.
    #[test]
    fn test_batch_collection_stops_at_a_full_batch() {
        let (tx, mut rx) = mpsc::channel::<Arrival>(INGEST_BATCH + 16);
        for n in 0..INGEST_BATCH + 10 {
            tx.try_send(Arrival::Header(vec![(n % 251) as u8])).unwrap();
        }
        let first = rx.try_recv().unwrap();
        let batch = collect_batch(first, &mut rx, BATCH_GRACE);

        assert_eq!(batch.len(), INGEST_BATCH, "the batch is capped");
        let mut left = 0;
        while rx.try_recv().is_ok() {
            left += 1;
        }
        assert_eq!(left, 10, "the rest stays queued for the next batch");
    }

    /// A stream of refusals spaced inside the grace must not hold a batch open forever
    /// (#1537): refusals count towards the batch's total-arrival cap, so the batch ends at
    /// the cap while the stream is still flowing. Before the cap, each refusal restarted
    /// the idle grace and `collect_batch` returned only once the stream closed.
    #[test]
    fn test_batch_collection_refused_stream_ends_at_the_total_cap() {
        const SENT: usize = BATCH_MAX_ARRIVALS * 3;
        let (tx, mut rx) = mpsc::channel::<Arrival>(SENT + 16);
        let pacer = std::thread::spawn(move || {
            for _ in 0..SENT {
                tx.try_send(Arrival::Refused).unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        let first = rx.blocking_recv().expect("the pacer went away");
        let batch = collect_batch(first, &mut rx, TEST_GRACE);
        // The batch must end at the cap while the stream is still flowing: when it
        // returns, the pacer still has most of its sends (and their 2 ms sleeps) ahead of
        // it, so it cannot have finished. Checking the pacer states the property directly;
        // the wall-clock version raced the pacer's own scheduling under load (#3199).
        assert!(
            !pacer.is_finished(),
            "the batch ended while the stream was still flowing"
        );
        pacer.join().unwrap();

        assert_eq!(
            batch.len(),
            BATCH_MAX_ARRIVALS,
            "a refused stream ends the batch at the total-arrival cap"
        );
        assert!(
            batch
                .iter()
                .all(|arrival| matches!(arrival, Arrival::Refused)),
            "the capped batch holds the refusals it collected"
        );
    }

    /// The ingest worker tallies a refused stream and commits the headers queued with it
    /// (#1537): the refusals are counted, not held uncommitted behind a batch that never
    /// ends, and the one real header among them is stored.
    #[test]
    fn test_ingest_tallies_refusals_and_commits_queued_headers() {
        let (_dir, store) = open();
        let signer = key(31);
        let events = chain_of(&signer, 1, group(31));
        let header = events[0].bytes.clone();

        const REFUSALS: usize = BATCH_MAX_ARRIVALS + 10;
        let (tx, rx) = mpsc::channel::<Arrival>(REFUSALS + 16);
        let producer = std::thread::spawn(move || {
            for _ in 0..REFUSALS {
                tx.try_send(Arrival::Refused).unwrap();
                std::thread::sleep(Duration::from_millis(1));
            }
            tx.try_send(Arrival::Header(header)).unwrap();
        });
        let tally = ingest_arrivals(&store, rx).unwrap();
        producer.join().unwrap();

        assert_eq!(tally.refused, REFUSALS as u32, "every refusal is tallied");
        assert_eq!(tally.accepted, 1, "the queued header is committed");
        let refs: Vec<&SigningKey> = vec![&signer];
        assert_eq!(
            applied(&store, &refs, 0)[0].as_deref(),
            Some(events[0].bytes.as_slice())
        );
    }

    /// A store that has forked `alice`. It holds the first `held` events of the honest chain, which
    /// has three. Its fork proof is the honest and rival headers at seq 1, so its applied prefix is
    /// seq 0. Returns the store, the whole honest chain, and the rival.
    fn forked_store(
        alice: &SigningKey,
        topic: Hash,
        held: usize,
    ) -> (tempfile::TempDir, SharedEventStore, Vec<Event>, Event) {
        let (dir, store) = open();
        let honest = chain_of(alice, 3, topic);
        // The rival is another seq 1, with the same backlink as the honest seq 1.
        ingest_all(&store, &honest[..held]);
        let rival_ext = ChainExt {
            kind: "rival".to_owned(),
            group: Some(group(9)),
            after: Vec::new(),
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        };
        let rival = sign(alice, 1, Some(honest[0].id), None, rival_ext).unwrap();
        assert!(matches!(
            store.ingest(&rival.bytes, None, 0).unwrap(),
            Ingest::Fork { seq: 1, .. }
        ));
        (dir, store, honest, rival)
    }

    #[tokio::test]
    async fn test_fork_proofs_are_not_carried_and_the_log_is_the_applied_prefix() {
        let topic = group(3);
        let alice = key(7);
        let who = alice.verifying_key();
        let (_da, store_a, _honest, rival) = forked_store(&alice, topic, 3);
        let (_db, store_b) = open();
        // A's view, before the sync: seq 0 applied, nothing past it.
        assert_eq!(
            store_a
                .read(|s| Ok(s.chain(who.as_bytes())?.map(|c| c.next_seq)))
                .unwrap(),
            Some(1),
            "the applied prefix stops at the fork point"
        );

        let (server, _router, mut results) = responder(&store_a).await;
        let client = endpoint().await;
        let outcome = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap();
        results.recv().await.unwrap().unwrap();

        // B receives the applied prefix, seq 0, and nothing else from alice.
        assert_eq!(outcome.received.accepted, 1);
        assert_eq!(
            applied(&store_b, &[&alice], 2),
            vec![applied(&store_a, &[&alice], 0)[0].clone(), None, None,],
            "B holds seq 0 only"
        );
        // B has no fork proof, and never saw the rival. A keeps its own proof.
        assert!(
            store_b
                .read(|s| Ok(s.fork_proof(who.as_bytes())?))
                .unwrap()
                .is_none()
        );
        assert!(
            store_b
                .read(|s| Ok(s.event_by_id(&rival.id)?))
                .unwrap()
                .is_none()
        );
        assert!(
            store_a
                .read(|s| Ok(s.fork_proof(who.as_bytes())?))
                .unwrap()
                .is_some()
        );
        store_b.check_invariants().unwrap();
    }

    #[tokio::test]
    async fn test_a_voided_event_does_not_abort_the_batch_after_it() {
        // Two authors. The forked one sorts first, so its voided event comes before the other
        // author's events in the batch.
        let topic = group(4);
        let (first, second) = (key(8), key(9));
        let (x, y) = if first.verifying_key() < second.verifying_key() {
            (first, second)
        } else {
            (second, first)
        };
        // A holds seq 0 and seq 1 of x. Seq 2 links above the fork point, so it is kept as voided
        // evidence rather than refused when it arrives.
        let (_da, store_a, honest_x, _rival) = forked_store(&x, topic, 2);
        let y_events = chain_of(&y, 5, topic);
        // B has x's honest chain, through seq 2, and y's five events. A has only the prefix up to
        // x's fork point, and none of y's events.
        let (_db, store_b) = open();
        ingest_all(&store_b, &honest_x);
        ingest_all(&store_b, &y_events);

        let (server, _router, mut results) = responder(&store_a).await;
        let client = endpoint().await;
        let outcome = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap();
        let answered = results.recv().await.unwrap().unwrap();

        // The batch is seq 1 and seq 2 of x, then five events of y. Seq 1 is already held as a proof
        // header, and seq 2 is above the fork point. It is counted as voided, and y's five still
        // arrive.
        assert_eq!(answered.received.duplicates, 1, "seq 1 is a proof header");
        assert_eq!(answered.received.voided, 1, "seq 2 is above the fork point");
        assert_eq!(
            answered.received.refused, 0,
            "seq 2 is retained as evidence"
        );
        assert_eq!(answered.received.accepted, 5, "every event of y arrives");
        assert_eq!(outcome.metrics.sent_operations, 7);
        let refs = [&y];
        assert_eq!(applied(&store_a, &refs, 4), applied(&store_b, &refs, 4));
        assert!(
            store_a
                .read(|s| Ok(s.chain(x.verifying_key().as_bytes())?.map(|c| c.next_seq)))
                .unwrap()
                == Some(1),
            "x stays at its fork point"
        );
        store_a.check_invariants().unwrap();
    }

    /// A peer that accepts and never answers. A session with it must end at its deadline.
    #[derive(Debug)]
    struct Silent;

    impl ProtocolHandler for Silent {
        async fn accept(&self, _conn: Connection) -> Result<(), AcceptError> {
            std::future::pending::<()>().await;
            Ok(())
        }
    }

    #[tokio::test]
    async fn test_a_silent_peer_times_out() {
        let (_d, store) = open();
        let server = endpoint().await;
        let _router = Router::builder(server.clone())
            .accept(SYNC_ALPN, Silent)
            .spawn();
        let client = endpoint().await;
        let started = std::time::Instant::now();
        let error = sync_with_legacy(
            &client,
            loopback(&server),
            &store,
            group(5),
            &bootstrap(),
            Duration::from_millis(300),
        )
        .await
        .unwrap_err();

        assert!(
            matches!(error, SyncError::Timeout(_)),
            "a silent peer ends the session at its deadline, got {error}"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// The initiator asked for `LogSync`, and a peer answers range. The initiator must refuse it.
    #[derive(Debug)]
    struct Misanswers;

    impl ProtocolHandler for Misanswers {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            let Ok((mut send, mut recv)) = conn.accept_bi().await else {
                return Ok(());
            };
            let _ = read_frame(&mut recv).await;
            let answer = postcard::to_allocvec(&Answer::Agree(SyncMethod::Range)).unwrap();
            let _ = write_frame(&mut send, &answer).await;
            std::future::pending::<()>().await;
            Ok(())
        }
    }

    #[tokio::test]
    async fn test_an_answer_for_another_method_is_refused_by_the_initiator() {
        let (_d, store) = open();
        let server = endpoint().await;
        let _router = Router::builder(server.clone())
            .accept(SYNC_ALPN, Misanswers)
            .spawn();
        let client = endpoint().await;
        let error = sync_with_legacy(
            &client,
            loopback(&server),
            &store,
            group(6),
            &bootstrap(),
            Duration::from_secs(10),
        )
        .await
        .unwrap_err();

        assert!(
            matches!(
                error,
                SyncError::Mismatch {
                    requested: SyncMethod::Log,
                    answered: SyncMethod::Range,
                }
            ),
            "got {error}"
        );
    }

    #[tokio::test]
    async fn test_the_initiator_chooses_and_a_responder_that_cannot_run_it_refuses_on_both_sides() {
        let topic = group(7);
        let alice = key(10);
        let events = chain_of(&alice, 3, topic);
        let (_da, store_a) = open();
        let (_db, store_b) = open();
        ingest_all(&store_a, &events);
        let before = applied(&store_b, &[&alice], 2);

        let (server, _router, mut results) = responder(&store_a).await;
        let client = endpoint().await;
        // Synced before, with no difference: the rule picks range, which a LogSyncOnly responder does not run.
        let synced = Estimate {
            chains: 1,
            difference: 0,
            last_completed_sync_ms: Some(1),
        };
        assert_eq!(choose(&synced), SyncMethod::Range);
        let error = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &synced,
            DEADLINE,
        )
        .await
        .unwrap_err();
        let answered = results.recv().await.unwrap();

        assert!(
            matches!(error, SyncError::Refused(SyncMethod::Range)),
            "got {error}"
        );
        assert!(
            matches!(answered, Err(SyncError::Refused(SyncMethod::Range))),
            "the responder refused the same method, got {answered:?}"
        );
        assert_eq!(applied(&store_b, &[&alice], 2), before, "nothing moved");
    }

    /// #179: one peer/store pair syncs under the one handshake by Log first and by
    /// Range second, and the two stores end equal after each.
    #[tokio::test]
    async fn test_one_pair_syncs_by_log_then_by_range_under_one_handshake() {
        let topic = group(8);
        let (alice, bob) = (key(11), key(12));
        let alice_events = chain_of(&alice, 6, topic);
        let bob_events = chain_of(&bob, 4, topic);
        let (_da, store_a) = open();
        let (_db, store_b) = open();
        // A has alice 0 to 4. B has alice 0 to 2.
        ingest_all(&store_a, &alice_events[..5]);
        ingest_all(&store_b, &alice_events[..3]);

        let (server, _router, mut results) =
            responder_support(&store_a, Arc::new(LogAndRange)).await;
        let client = endpoint().await;

        // First sync: unbootstrapped, so the rule picks Log.
        let logged = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap();
        let logged_answered = results.recv().await.unwrap().unwrap();
        assert_eq!(logged.method, SyncMethod::Log);
        assert_eq!(logged_answered.method, SyncMethod::Log);
        assert_eq!(logged.received.accepted, 2, "B lacked alice 3 and 4");
        assert_eq!(
            applied(&store_a, &[&alice], 5),
            applied(&store_b, &[&alice], 5),
            "the Log session converged the pair"
        );

        // A gains bob's chain and alice's next event. Second sync: bootstrapped with
        // a small difference, so the rule picks Range — over the same handshake.
        ingest_all(&store_a, &bob_events);
        ingest_all(&store_a, &alice_events[5..]);
        let synced = Estimate {
            chains: 2,
            difference: 0,
            last_completed_sync_ms: Some(1),
        };
        assert_eq!(choose(&synced), SyncMethod::Range);
        let ranged = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &synced,
            DEADLINE,
        )
        .await
        .unwrap();
        let ranged_answered = results.recv().await.unwrap().unwrap();
        assert_eq!(ranged.method, SyncMethod::Range);
        assert_eq!(
            ranged_answered.method,
            SyncMethod::Range,
            "both sides ran Range"
        );
        assert_eq!(
            ranged.received.accepted, 5,
            "B lacked bob 0 to 3 and alice 5"
        );
        assert_eq!(ranged_answered.received.accepted, 0, "A lacked nothing");
        let all = [&alice, &bob];
        assert_eq!(
            applied(&store_a, &all, 5),
            applied(&store_b, &all, 5),
            "the Range session converged the pair"
        );
        store_a.check_invariants().unwrap();
        store_b.check_invariants().unwrap();
    }

    /// IDEA-0208: the initiator's first session with a peer runs `LogSync`, its history then
    /// gives a small estimate, and the next session runs Range over the same handshake.
    #[tokio::test]
    async fn test_the_initiator_records_history_and_moves_from_log_to_range() {
        let topic = group(9);
        let alice = key(21);
        let alice_events = chain_of(&alice, 4, topic);
        let (_da, store_a) = open();
        let (_db, store_b) = open();
        ingest_all(&store_a, &alice_events[..3]);

        let (server, _router, mut results) =
            responder_support(&store_a, Arc::new(LogAndRange)).await;
        let client = endpoint().await;
        let mut initiator = Initiator::new();
        let peer = server.id();
        assert_eq!(
            initiator
                .estimate(topic, peer, 1_000, 0)
                .last_completed_sync_ms,
            None
        );

        let first = initiator
            .sync(
                &client,
                loopback(&server),
                &store_b,
                topic,
                1_000,
                1_000,
                DEADLINE,
                None,
            )
            .await
            .unwrap();
        results.recv().await.unwrap().unwrap();
        assert_eq!(
            first.method,
            SyncMethod::Log,
            "an unknown peer starts with LogSync"
        );
        assert_eq!(first.received.accepted, 3);
        let record = initiator
            .history()
            .record(topic.as_bytes(), peer.as_bytes())
            .copied()
            .unwrap();
        assert_eq!(record.last_completed_ms, 1_000);
        assert_eq!(record.last_method, SyncMethod::Log);

        // One completed session: the estimate is the last exchange (3), under the crossover
        // for 1,000 chains, so the next session runs Range.
        ingest_all(&store_a, &alice_events[3..]);
        let second = initiator
            .sync(
                &client,
                loopback(&server),
                &store_b,
                topic,
                1_000,
                2_000,
                DEADLINE,
                None,
            )
            .await
            .unwrap();
        results.recv().await.unwrap().unwrap();
        assert_eq!(second.method, SyncMethod::Range);
        assert_eq!(second.received.accepted, 1);
        assert_eq!(
            applied(&store_a, &[&alice], 4),
            applied(&store_b, &[&alice], 4)
        );

        let restored = SyncHistory::from_bytes(&initiator.history().to_bytes().unwrap()).unwrap();
        assert_eq!(&restored, initiator.history());
    }

    /// #179: a first frame that is not a `Request` is refused as a frame error, never
    /// reinterpreted as another session shape.
    #[tokio::test]
    async fn test_a_first_frame_that_is_not_a_request_is_refused() {
        let (_d, store) = open();
        let (server, _router, mut results) = responder(&store).await;
        let client = endpoint().await;
        let conn = connect(&client, loopback(&server), SYNC_ALPN)
            .await
            .unwrap();
        let (mut send, _recv) = conn.open_bi().await.unwrap();
        write_frame(&mut send, &[0xff, 0xfe, 0xfd]).await.unwrap();
        send.finish().unwrap();
        let answered = results.recv().await.unwrap();
        assert!(
            matches!(answered, Err(SyncError::Frame(_))),
            "a foreign first frame is a frame error, got {answered:?}"
        );
    }

    #[tokio::test]
    async fn test_a_first_request_with_trailing_bytes_is_refused() {
        let (_d, store) = open();
        let (server, _router, mut results) = responder(&store).await;
        let client = endpoint().await;
        let conn = connect(&client, loopback(&server), SYNC_ALPN)
            .await
            .unwrap();
        let (mut send, _recv) = conn.open_bi().await.unwrap();
        let request = Request {
            topic: group(16),
            method: SyncMethod::Log,
        };
        let mut frame = postcard::to_allocvec(&request).unwrap();
        frame.push(0x00);
        write_frame(&mut send, &frame).await.unwrap();
        send.finish().unwrap();
        let answered = results.recv().await.unwrap();

        assert!(
            matches!(answered, Err(SyncError::Frame(_))),
            "a padded Request is a frame error, got {answered:?}"
        );
    }

    #[derive(Debug)]
    struct PaddedLogSyncPeer {
        inbound_frames: Vec<Vec<u8>>,
    }

    impl ProtocolHandler for PaddedLogSyncPeer {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            let Ok((mut send, mut recv)) = conn.accept_bi().await else {
                return Ok(());
            };
            if !matches!(read_frame(&mut recv).await, Ok(Some(_))) {
                return Ok(());
            }
            let answer = postcard::to_allocvec(&Answer::Agree(SyncMethod::Log)).unwrap();
            write_frame(&mut send, &answer).await.unwrap();
            for frame in &self.inbound_frames {
                write_frame(&mut send, frame).await.unwrap();
            }
            conn.closed().await;
            Ok(())
        }
    }

    #[tokio::test]
    async fn test_a_padded_log_sync_operation_errors_before_ingest() {
        let topic = group(17);
        let signer = key(17);
        let operation = chain_of(&signer, 1, topic).remove(0);
        let header = operation.bytes;

        let mut have = p2panda_core::logs::LogHeights::new();
        have.entry(signer.verifying_key())
            .or_default()
            .insert(ChainLog, 1);
        let have = postcard::to_allocvec(&LogSyncMessage::<ChainLog>::Have(have)).unwrap();
        let presync = postcard::to_allocvec(&LogSyncMessage::<ChainLog>::PreSync {
            total_operations: 1,
            total_bytes: u32::try_from(header.len()).unwrap(),
        })
        .unwrap();
        let mut padded_operation =
            postcard::to_allocvec(&LogSyncMessage::<ChainLog>::Operation((header, None))).unwrap();
        padded_operation.push(0xde);

        let server = endpoint().await;
        let peer = PaddedLogSyncPeer {
            inbound_frames: vec![have, presync, padded_operation],
        };
        let _router = Router::builder(server.clone())
            .accept(SYNC_ALPN, peer)
            .spawn();
        let (_d, store) = open();
        let before = applied(&store, &[&signer], 0);
        let client = endpoint().await;
        let error = sync_with_legacy(
            &client,
            loopback(&server),
            &store,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap_err();

        assert!(
            matches!(&error, SyncError::LogSync(message) if message.contains("Frame")),
            "the session reports its malformed message-stream error, got {error:#}"
        );
        assert_eq!(
            applied(&store, &[&signer], 0),
            before,
            "the padded operation never reaches the ingest worker"
        );
    }

    /// A valid signed sync carrier must pass the receiver's admission pipeline before the
    /// underlying chain event reaches the store. The envelope signer is the presenting peer;
    /// the chain event may have a different author.
    #[tokio::test]
    async fn test_signed_log_sync_carrier_is_admitted_before_ingest() {
        let topic = group(23);
        let author = key(23);
        let event = chain_of(&author, 1, topic).remove(0);
        let client = endpoint_as(iroh_base::SecretKey::from_bytes(&[24; 32])).await;
        let server = endpoint_as(iroh_base::SecretKey::from_bytes(&[25; 32])).await;
        let (_source_dir, source_store) = open();
        let (_target_dir, target_store) = open();
        ingest_all(&source_store, std::slice::from_ref(&event));
        let before = applied(&target_store, &[&author], 0);

        let client_admission = admitted_config("relay-24", 24, server.id(), "relay-25", 25, topic);
        let server_admission = admitted_config("relay-25", 25, client.id(), "relay-24", 24, topic);
        let server_router = Router::builder(server.clone())
            .accept(
                SYNC_ALPN_V2,
                SyncProtocol::new(
                    target_store.clone(),
                    LogSyncOnly,
                    testing::open_gate(),
                    server_admission,
                ),
            )
            .spawn();
        let outcome = sync_with(
            &client,
            loopback(&server),
            &source_store,
            topic,
            &bootstrap(),
            DEADLINE,
            client_admission,
        )
        .await
        .unwrap();
        drop(server_router);

        assert_eq!(outcome.method, SyncMethod::Log);
        assert_eq!(outcome.metrics.sent_operations, 1);
        assert_eq!(
            applied(&target_store, &[&author], 0),
            vec![Some(event.bytes)],
            "the admission gate accepts a relayed event with separate peer and author keys"
        );
        assert_eq!(before, vec![None]);
    }

    #[tokio::test]
    async fn test_unsigned_log_sync_operation_is_rejected_before_ingest() {
        let topic = group(25);
        let author = key(25);
        let event = chain_of(&author, 1, topic).remove(0);
        let header = event.bytes.clone();
        let have = {
            let mut heights = p2panda_core::logs::LogHeights::new();
            heights
                .entry(author.verifying_key())
                .or_default()
                .insert(ChainLog, 1);
            postcard::to_allocvec(&LogSyncMessage::<ChainLog>::Have(heights)).unwrap()
        };
        let presync = postcard::to_allocvec(&LogSyncMessage::<ChainLog>::PreSync {
            total_operations: 1,
            total_bytes: u32::try_from(header.len()).unwrap(),
        })
        .unwrap();
        let operation =
            postcard::to_allocvec(&LogSyncMessage::<ChainLog>::Operation((header, None))).unwrap();

        let (_dir, store) = open();
        let before = applied(&store, &[&author], 0);
        let client = endpoint_as(iroh_base::SecretKey::from_bytes(&[24; 32])).await;
        let admission = admitted_config("relay-25", 25, client.id(), "relay-24", 24, topic);
        let (server, _router, mut results) = responder_admitted(&store, admission).await;
        let conn = connect(&client, loopback(&server), SYNC_ALPN_V2)
            .await
            .unwrap();
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        send_message(
            &mut send,
            &Request {
                topic,
                method: SyncMethod::Log,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            next_message::<Answer>(&mut recv).await.unwrap(),
            Answer::Agree(SyncMethod::Log)
        );
        for frame in [&have, &presync, &operation] {
            write_frame(&mut send, frame).await.unwrap();
        }
        send.finish().unwrap();
        while let Ok(Some(_frame)) = read_frame(&mut recv).await {}
        let result = results.recv().await.unwrap();
        conn.close(0_u32.into(), b"done");

        assert!(
            result.is_err(),
            "the admitted receiver refuses unsigned operations"
        );
        assert_eq!(
            applied(&store, &[&author], 0),
            before,
            "the unsigned operation never reaches the event store"
        );
    }

    #[tokio::test]
    async fn test_wrong_tenant_carrier_is_rejected_before_ingest() {
        let topic = group(26);
        let author = key(26);
        let event = chain_of(&author, 1, topic).remove(0);
        let header = event.bytes.clone();
        let relay_key = ed25519_dalek::SigningKey::from_bytes(&[24; 32]);
        let body = Body {
            domain: SYNC_DOMAIN.to_owned(),
            context: topic.to_string(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "relay-24".to_owned(),
            key: relay_key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(HashProfile::RawBlake3_256, &header).unwrap(),
            payload_length: u64::try_from(header.len()).unwrap(),
        };
        let carrier = Envelope::sign(body, header.clone(), &relay_key)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        let have = {
            let mut heights = p2panda_core::logs::LogHeights::new();
            heights
                .entry(author.verifying_key())
                .or_default()
                .insert(ChainLog, 1);
            postcard::to_allocvec(&LogSyncMessage::<ChainLog>::Have(heights)).unwrap()
        };
        let presync = postcard::to_allocvec(&LogSyncMessage::<ChainLog>::PreSync {
            total_operations: 1,
            total_bytes: u32::try_from(header.len()).unwrap(),
        })
        .unwrap();
        let operation = postcard::to_allocvec(&LogSyncMessage::<ChainLog>::Operation((
            header,
            Some(carrier),
        )))
        .unwrap();

        let (_dir, store) = open();
        let before = applied(&store, &[&author], 0);
        let client = endpoint_as(iroh_base::SecretKey::from_bytes(&[24; 32])).await;
        let admission = admitted_config_with_remote_scope(
            "relay-25",
            25,
            client.id(),
            "relay-24",
            24,
            topic,
            group(99).to_string(),
        );
        let (server, _router, mut results) = responder_admitted(&store, admission).await;
        let conn = connect(&client, loopback(&server), SYNC_ALPN_V2)
            .await
            .unwrap();
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        send_message(
            &mut send,
            &Request {
                topic,
                method: SyncMethod::Log,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            next_message::<Answer>(&mut recv).await.unwrap(),
            Answer::Agree(SyncMethod::Log)
        );
        for frame in [&have, &presync, &operation] {
            write_frame(&mut send, frame).await.unwrap();
        }
        send.finish().unwrap();
        while let Ok(Some(_frame)) = read_frame(&mut recv).await {}
        let result = results.recv().await.unwrap();
        conn.close(0_u32.into(), b"done");

        assert!(
            result.is_err(),
            "a carrier outside the authenticated tenant is refused"
        );
        assert_eq!(
            applied(&store, &[&author], 0),
            before,
            "the unauthorized carrier never reaches the event store"
        );
    }

    #[tokio::test]
    async fn test_replayed_refused_carrier_is_reported_before_ingest() {
        let topic = group(27);
        let author = key(27);
        let event = chain_of(&author, 2, topic).remove(1);
        let header = event.bytes.clone();
        let relay_key = ed25519_dalek::SigningKey::from_bytes(&[24; 32]);
        let body = Body {
            domain: SYNC_DOMAIN.to_owned(),
            context: topic.to_string(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "relay-24".to_owned(),
            key: relay_key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(HashProfile::RawBlake3_256, &header).unwrap(),
            payload_length: u64::try_from(header.len()).unwrap(),
        };
        let carrier = Envelope::sign(body, header.clone(), &relay_key)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        let mut heights = p2panda_core::logs::LogHeights::new();
        heights
            .entry(author.verifying_key())
            .or_default()
            .insert(ChainLog, 2);
        let have = postcard::to_allocvec(&LogSyncMessage::<ChainLog>::Have(heights)).unwrap();
        let presync = postcard::to_allocvec(&LogSyncMessage::<ChainLog>::PreSync {
            total_operations: 1,
            total_bytes: u32::try_from(header.len()).unwrap(),
        })
        .unwrap();
        let operation = postcard::to_allocvec(&LogSyncMessage::<ChainLog>::Operation((
            header,
            Some(carrier),
        )))
        .unwrap();

        let (_dir, store) = open_with_limits(WaitingLimits::new(0, u64::MAX));
        let before = applied(&store, &[&author], 1);
        let client = endpoint_as(iroh_base::SecretKey::from_bytes(&[24; 32])).await;
        let admission = admitted_config("relay-25", 25, client.id(), "relay-24", 24, topic);
        let (server, _router, mut results) = responder_admitted(&store, admission).await;

        for _ in 0..2 {
            let conn = connect(&client, loopback(&server), SYNC_ALPN_V2)
                .await
                .unwrap();
            let (mut send, mut recv) = conn.open_bi().await.unwrap();
            send_message(
                &mut send,
                &Request {
                    topic,
                    method: SyncMethod::Log,
                },
            )
            .await
            .unwrap();
            assert_eq!(
                next_message::<Answer>(&mut recv).await.unwrap(),
                Answer::Agree(SyncMethod::Log)
            );
            for frame in [&have, &presync, &operation] {
                write_frame(&mut send, frame).await.unwrap();
            }
            send.finish().unwrap();
            while let Ok(Some(_frame)) = read_frame(&mut recv).await {}
            let outcome = results.recv().await.unwrap().unwrap();
            assert_eq!(outcome.received.refused, 1);
            conn.close(0_u32.into(), b"done");
        }

        assert_eq!(
            applied(&store, &[&author], 1),
            before,
            "a committed refusal stays absent and the replay is not reported as stored"
        );
    }

    #[tokio::test]
    async fn test_signed_session_rejects_a_legacy_alpn_before_ingest() {
        let topic = group(28);
        let author = key(28);
        let event = chain_of(&author, 1, topic).remove(0);
        let (_source_dir, source_store) = open();
        let (_target_dir, target_store) = open();
        ingest_all(&source_store, std::slice::from_ref(&event));
        let before = applied(&target_store, &[&author], 0);

        let (legacy_server, _router, mut results) = responder(&target_store).await;
        let client = endpoint_as(iroh_base::SecretKey::from_bytes(&[24; 32])).await;
        let (_probe_dir, probe_store) = open();
        let legacy_client_result = sync_with_legacy(
            &client,
            loopback(&legacy_server),
            &probe_store,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap();
        let legacy_server_result = results.recv().await.unwrap().unwrap();
        assert_eq!(legacy_client_result.method, SyncMethod::Log);
        assert_eq!(legacy_server_result.method, SyncMethod::Log);

        let admission = admitted_config(
            "relay-24",
            24,
            legacy_server.id(),
            "legacy-server",
            25,
            topic,
        );
        let result = sync_with(
            &client,
            loopback(&legacy_server),
            &source_store,
            topic,
            &bootstrap(),
            DEADLINE,
            admission,
        )
        .await;

        assert!(
            matches!(result, Err(SyncError::Connect(_))),
            "a v1-only peer is rejected at ALPN negotiation"
        );
        assert_eq!(applied(&target_store, &[&author], 0), before);
    }

    #[tokio::test]
    async fn test_admitted_v2_responder_refuses_range_before_ingest() {
        let topic = group(29);
        let author = key(29);
        let (_dir, target_store) = open();
        let before = applied(&target_store, &[&author], 0);
        let server = endpoint().await;
        let client = endpoint().await;
        let admission = admitted_config("relay-25", 25, client.id(), "relay-24", 24, topic);
        let router = Router::builder(server.clone())
            .accept(
                SYNC_ALPN_V2,
                SyncProtocol::new(
                    target_store.clone(),
                    LogAndRange,
                    testing::open_gate(),
                    admission,
                ),
            )
            .spawn();
        let conn = connect(&client, loopback(&server), SYNC_ALPN_V2)
            .await
            .unwrap();
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        send_message(
            &mut send,
            &Request {
                topic,
                method: SyncMethod::Range,
            },
        )
        .await
        .unwrap();
        send.finish().unwrap();
        assert_eq!(
            next_message::<Answer>(&mut recv).await.unwrap(),
            Answer::Refuse
        );
        assert_eq!(
            applied(&target_store, &[&author], 0),
            before,
            "an admitted v2 session never enters the raw range-ingest path"
        );
        conn.close(0_u32.into(), b"done");
        drop(router);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn test_full_postcard_messages_reject_any_nonempty_suffix(
            suffix in proptest::collection::vec(any::<u8>(), 1..32),
        ) {
            // Oracle: a clean postcard encoding round-trips; any generated nonempty suffix
            // violates full frame consumption and must be refused.
            let request = Request { topic: group(18), method: SyncMethod::Log };
            let frame = postcard::to_allocvec(&request).unwrap();
            prop_assert_eq!(decode_full_message::<Request>(&frame).unwrap(), request);

            let mut padded = frame;
            padded.extend_from_slice(&suffix);
            prop_assert!(matches!(
                decode_full_message::<Request>(&padded),
                Err(SyncError::Frame(_))
            ));
        }
    }

    /// P6.5: open pull is today's behaviour. A stranger pulls every event of the topic.
    #[tokio::test]
    async fn test_pull_policy_open_log_session_serves_a_non_member() {
        let topic = group(10);
        let alice = key(20);
        let (_da, store_a) = open();
        let (_db, store_b) = open();
        ingest_all(&store_a, &chain_of(&alice, 4, topic));
        let (server, _router, mut results) = responder(&store_a).await;
        let client = endpoint_as(testing::key(0xd9)).await;
        let outcome = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap();
        results.recv().await.unwrap().unwrap();

        assert_eq!(
            outcome.received.accepted, 4,
            "a stranger pulled every event"
        );
        assert_eq!(
            applied(&store_a, &[&alice], 3),
            applied(&store_b, &[&alice], 3)
        );
    }

    /// P6.5: the members option refuses a stranger before any event is sent. The stranger gets
    /// `Refuse`, the responder reports the refusal, and the stranger's store does not change.
    #[tokio::test]
    async fn test_pull_policy_members_log_refuses_a_non_member_and_sends_no_event() {
        let topic = group(11);
        let alice = key(22);
        let (_da, store_a) = open();
        let (_db, store_b) = open();
        ingest_all(&store_a, &chain_of(&alice, 4, topic));
        let before = applied(&store_b, &[&alice], 3);
        // The founder is the only member. The dialer is a stranger.
        let world = testing::docs_world(
            testing::key(0xd0).public(),
            testing::key(0xd2).public(),
            false,
        );
        let gate = PullGate::new(PullPolicy::Members, testing::WORLD, testing::live(world));
        let (server, _router, mut results) = responder_gated(&store_a, gate).await;
        let client = endpoint_as(testing::key(0xd1)).await;
        let error = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap_err();
        let answered = results.recv().await.unwrap();

        assert!(
            matches!(error, SyncError::Refused(SyncMethod::Log)),
            "got {error}"
        );
        assert!(
            matches!(answered, Err(SyncError::PullRefused)),
            "got {answered:?}"
        );
        assert_eq!(
            applied(&store_b, &[&alice], 3),
            before,
            "no event crossed to the stranger"
        );
    }

    /// P6.5: a member gets every event under the members option.
    #[tokio::test]
    async fn test_pull_policy_members_log_serves_a_member_everything() {
        let topic = group(12);
        let alice = key(23);
        let (_da, store_a) = open();
        let (_db, store_b) = open();
        ingest_all(&store_a, &chain_of(&alice, 4, topic));
        let world = testing::docs_world(
            testing::key(0xd0).public(),
            testing::key(0xd3).public(),
            false,
        );
        let gate = PullGate::new(PullPolicy::Members, testing::WORLD, testing::live(world));
        let (server, _router, mut results) = responder_gated(&store_a, gate).await;
        let client = endpoint_as(testing::key(0xd3)).await;
        let outcome = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap();
        results.recv().await.unwrap().unwrap();

        assert_eq!(
            outcome.received.accepted, 4,
            "the member pulled every event"
        );
        assert_eq!(
            applied(&store_a, &[&alice], 3),
            applied(&store_b, &[&alice], 3)
        );
    }

    /// #2245: a peer blocked by key is refused by the responder's gate
    /// before any event is sent, under the open policy included. The
    /// dialer gets `Refuse`, the responder reports the refusal, and the
    /// blocked peer's store does not change.
    #[tokio::test]
    async fn test_blocked_peer_log_session_is_refused_and_sends_no_event() {
        let topic = group(14);
        let alice = key(26);
        let (_da, store_a) = open();
        let (_db, store_b) = open();
        ingest_all(&store_a, &chain_of(&alice, 4, topic));
        let before = applied(&store_b, &[&alice], 3);
        let gate = testing::open_gate().with_blocks(testing::stub_blocks(
            &[*testing::key(0xd5).public().as_bytes()],
            &[],
        ));
        let (server, _router, mut results) = responder_gated(&store_a, gate).await;
        let client = endpoint_as(testing::key(0xd5)).await;
        let error = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap_err();
        let answered = results.recv().await.unwrap();

        assert!(
            matches!(error, SyncError::Refused(SyncMethod::Log)),
            "got {error}"
        );
        assert!(
            matches!(answered, Err(SyncError::PullRefused)),
            "got {answered:?}"
        );
        assert_eq!(
            applied(&store_b, &[&alice], 3),
            before,
            "no event crossed to the blocked peer"
        );
    }

    /// #2245: a blocked topic tag is not pulled. The peer is not blocked
    /// and the gate is open, but the requested topic's hash bytes are a
    /// blocked tag, so the session is refused before the method is agreed.
    #[tokio::test]
    async fn test_blocked_topic_tag_log_session_is_refused_and_sends_no_event() {
        let topic = group(15);
        let alice = key(27);
        let (_da, store_a) = open();
        let (_db, store_b) = open();
        ingest_all(&store_a, &chain_of(&alice, 4, topic));
        let before = applied(&store_b, &[&alice], 3);
        let blocks = std::sync::Arc::new(testing::StubBlocks {
            peers: Default::default(),
            topics: [topic.as_bytes().to_vec()].into_iter().collect(),
            ips: Default::default(),
        });
        let gate = testing::open_gate().with_blocks(blocks);
        let (server, _router, mut results) = responder_gated(&store_a, gate).await;
        let client = endpoint_as(testing::key(0xd5)).await;
        let error = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap_err();
        let answered = results.recv().await.unwrap();

        assert!(
            matches!(error, SyncError::Refused(SyncMethod::Log)),
            "got {error}"
        );
        assert!(
            matches!(answered, Err(SyncError::PullRefused)),
            "got {answered:?}"
        );
        assert_eq!(
            applied(&store_b, &[&alice], 3),
            before,
            "no event crossed for the blocked topic"
        );
    }

    /// P6.5: membership is read when each session starts. A member removed from the fold is refused
    /// on its next session, and the events it pulled before stay. Nothing new crosses.
    #[tokio::test]
    async fn test_pull_policy_members_log_refuses_a_removed_member_on_the_next_session() {
        let topic = group(13);
        let (founder, member) = (testing::key(0xd0).public(), testing::key(0xd4).public());
        let access = testing::live(testing::docs_world(founder, member, false));
        let gate = PullGate::new(PullPolicy::Members, testing::WORLD, Arc::clone(&access));
        let alice = key(24);
        let (_da, store_a) = open();
        let (_db, store_b) = open();
        ingest_all(&store_a, &chain_of(&alice, 2, topic));
        let (server, _router, mut results) = responder_gated(&store_a, gate).await;
        let client = endpoint_as(testing::key(0xd4)).await;
        sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap();
        results.recv().await.unwrap().unwrap();
        assert_eq!(
            applied(&store_a, &[&alice], 1),
            applied(&store_b, &[&alice], 1),
            "the member pulled while it was a member"
        );

        // The removal lands, and the server gets new events for the topic.
        access.set(testing::docs_world(founder, member, true));
        let late = key(25);
        ingest_all(&store_a, &chain_of(&late, 2, topic));
        let before = applied(&store_b, &[&late], 1);
        let error = sync_with_legacy(
            &client,
            loopback(&server),
            &store_b,
            topic,
            &bootstrap(),
            DEADLINE,
        )
        .await
        .unwrap_err();
        let answered = results.recv().await.unwrap();

        assert!(
            matches!(error, SyncError::Refused(SyncMethod::Log)),
            "got {error}"
        );
        assert!(
            matches!(answered, Err(SyncError::PullRefused)),
            "got {answered:?}"
        );
        assert_eq!(
            applied(&store_b, &[&late], 1),
            before,
            "the refused pull sent nothing"
        );
    }
}
