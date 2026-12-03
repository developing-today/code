//! WebSocket presentation bridge for the optional authoritative world actor.
//!
//! This is only a transport adapter: the protocol lives in
//! [`id_worlds::world_session`] and is shared with the Iroh transport.

use axum::{
    Json,
    body::Bytes,
    extract::{
        Path, Query, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response, Sse, sse::Event},
};
use futures::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

use id_directory::directory::Refusal;
use id_directory::directory_auth::{Caller, Signed};
use id_directory::directory_view::DirectoryAction;
use id_worlds::world_hub::{ResolveError, WorldHub};
use id_worlds::world_session::{Inbound, InviteError, MAX_FRAME_BYTES, SessionIo, run_session};

use super::wss_https::{MAX_WS_MESSAGE_BYTES, WSS_SUBPROTOCOL, decode_carrier_message};

/// HTTP answer for a hub lease failure (#1067, F12.10): the global
/// ceilings (`Busy`, `TooManyWorlds`) stay 503, while a per-account
/// storage refusal is 507 with the quota message — never a 404 that
/// reads as "no such world". Paths that pass no account never see
/// the quota variant (a `None` account skips it); the arm is
/// explicit so a future account-plumbing slice cannot regress into
/// a silent 404.
pub(crate) fn lease_failure_response(error: &ResolveError) -> Response {
    match error {
        ResolveError::Busy | ResolveError::TooManyWorlds => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
        ResolveError::StorageQuota => (
            StatusCode::INSUFFICIENT_STORAGE,
            Json(serde_json::json!({ "error": error.message() })),
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct InviteRequest {
    display_name: String,
    /// World to invite into (default world if absent).
    world: Option<String>,
    expires_in_secs: Option<u64>,
    uses: Option<u32>,
}

/// Narrow, cloneable state for the world endpoints, separate from the rest of
/// the web state so the bridge can be served and tested standalone.
#[derive(Clone, Debug, Default)]
pub struct WorldWebState {
    /// The hosted worlds, when enabled.
    pub hub: Option<WorldHub>,
    /// Mark the directory explorer's session cookies `Secure`.
    pub cookie_secure: bool,
    /// World sessions held server-side for the HTTPS fallback carrier
    /// (#18618): a session keyed by its `/id/session/{id}` survives the
    /// HTTP request that created it, so presence and resume work over
    /// POST + SSE exactly as they do over the WebSocket bridge.
    pub https_sessions: HeldHttpsSessions,
}

/// Idle deadline for a held HTTPS session (#18618): with no inbound
/// frame for this long the session driver is closed, which ends the
/// session (leave, revocation and driver exit end it sooner).
pub const HTTPS_SESSION_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// Ceiling on simultaneously held HTTPS sessions per web state
/// (#5811 invariant 5: bounded everything). New session IDs past the
/// ceiling are refused with 503 instead of growing the map.
pub const MAX_HELD_HTTPS_SESSIONS: usize = 256;

/// How long a POST waits for the held session to go quiet before it
/// returns the frames produced since the POST arrived: the response
/// carries the batch's replies, never a half-burst.
const HTTPS_POST_QUIESCE: std::time::Duration = std::time::Duration::from_millis(150);

/// Overall cap on one POST's reply collection (the long-poll bound).
const HTTPS_POST_COLLECT_MAX: std::time::Duration = std::time::Duration::from_secs(10);

/// SSE keepalive cadence for a held session's stream (#18618: about
/// every 15 seconds) so proxies do not reap an idle stream.
const HTTPS_SSE_KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(15);

/// One held HTTPS fallback session: the driver task owns the world
/// session; POSTs feed its inbound queue and every outbound frame is
/// journaled in order, so the SSE leg can replay from any
/// `Last-Event-ID` and a POST response can carry the frames its batch
/// produced. The journal index + 1 is the SSE event id.
struct HeldHttpsSession {
    inbound: Mutex<Option<tokio::sync::mpsc::Sender<Inbound>>>,
    journal: Mutex<Vec<String>>,
    /// Journal length as a watch value: waiters (SSE streams, POST
    /// collectors) sleep on changes instead of polling.
    journal_len: tokio::sync::watch::Sender<u64>,
    finished: std::sync::atomic::AtomicBool,
    last_activity: Mutex<std::time::Instant>,
    /// Inbound units fed by POSTs / taken by the driver; the pair is
    /// the drain signal for POST reply collection.
    fed: std::sync::atomic::AtomicU64,
    received: std::sync::atomic::AtomicU64,
}

impl std::fmt::Debug for HeldHttpsSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeldHttpsSession")
            .field("frames", &self.journal_len())
            .field("finished", &self.is_finished())
            .finish_non_exhaustive()
    }
}

impl HeldHttpsSession {
    fn new(inbound: tokio::sync::mpsc::Sender<Inbound>) -> Self {
        Self {
            inbound: Mutex::new(Some(inbound)),
            journal: Mutex::new(Vec::new()),
            journal_len: tokio::sync::watch::Sender::new(0),
            finished: std::sync::atomic::AtomicBool::new(false),
            last_activity: Mutex::new(std::time::Instant::now()),
            fed: std::sync::atomic::AtomicU64::new(0),
            received: std::sync::atomic::AtomicU64::new(0),
        }
    }

    fn is_finished(&self) -> bool {
        self.finished.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn touch(&self) {
        if let Ok(mut last) = self.last_activity.lock() {
            *last = std::time::Instant::now();
        }
    }

    fn journal_len(&self) -> u64 {
        *self.journal_len.borrow()
    }

    fn frame_at(&self, index: u64) -> Option<String> {
        self.journal
            .lock()
            .ok()?
            .get(usize::try_from(index).ok()?)
            .cloned()
    }

    fn frames_since(&self, start: u64) -> Vec<String> {
        let Ok(journal) = self.journal.lock() else {
            return Vec::new();
        };
        let start = usize::try_from(start).unwrap_or(usize::MAX);
        journal.iter().skip(start).cloned().collect()
    }

    /// Feed one decoded inbound unit; false once the driver is gone.
    async fn feed(&self, frame: Inbound) -> bool {
        self.touch();
        let sender = {
            let Ok(guard) = self.inbound.lock() else {
                return false;
            };
            guard.clone()
        };
        let Some(sender) = sender else {
            return false;
        };
        if sender.send(frame).await.is_ok() {
            self.fed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    /// Total inbound units fed to this session so far.
    fn fed_count(&self) -> u64 {
        self.fed.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Total inbound units the driver has taken so far. A POST's
    /// batch is fully processed once this reaches the fed count
    /// snapshotted after feeding, plus one quiesce window for the
    /// replies the last unit produced.
    fn received_count(&self) -> u64 {
        self.received.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Journal one outbound frame from the driver.
    fn record(&self, frame: String) {
        self.touch();
        if let Ok(mut journal) = self.journal.lock() {
            journal.push(frame);
            let len = journal.len() as u64;
            self.journal_len.send_replace(len);
        }
    }

    /// Mark the session ended: no more inbound is accepted and every
    /// waiter wakes so streams close after draining the journal.
    fn finish(&self) {
        self.finished
            .store(true, std::sync::atomic::Ordering::SeqCst);
        if let Ok(mut guard) = self.inbound.lock() {
            *guard = None;
        }
        // Bump the watch so length waiters re-check `finished`.
        self.journal_len.send_modify(|len| *len = *len);
    }

    /// Collect the frames journaled since `start`. The wait ends when
    /// the driver has consumed `drained` inbound units and the journal
    /// has then been quiet for `quiesce`, when the session finishes,
    /// or when `max` elapses. A pure long-poll (`wait_for_first`)
    /// instead waits for the first new frame before the quiesce rule
    /// applies.
    async fn collect_since(
        &self,
        start: u64,
        drained: u64,
        wait_for_first: bool,
        quiesce: std::time::Duration,
        max: std::time::Duration,
    ) -> Vec<String> {
        let deadline = tokio::time::Instant::now() + max;
        let mut last_len = self.journal_len();
        let mut last_change = tokio::time::Instant::now();
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            let len = self.journal_len();
            if len != last_len {
                last_len = len;
                last_change = tokio::time::Instant::now();
            }
            if self.is_finished() || tokio::time::Instant::now() >= deadline {
                break;
            }
            let quiet = last_change.elapsed() >= quiesce;
            let caught_up = self.received_count() >= drained;
            if quiet && caught_up && (!wait_for_first || len > start) {
                break;
            }
        }
        self.frames_since(start)
    }
}

/// The `SessionIo` end of a held HTTPS session: inbound arrives from
/// POST batches, outbound is journaled for the SSE leg and the POST
/// responses. An idle gap past [`HTTPS_SESSION_IDLE_TIMEOUT`] reads
/// as a closed carrier, which ends the session.
struct HeldHttpsIo {
    inbound: tokio::sync::mpsc::Receiver<Inbound>,
    session: Arc<HeldHttpsSession>,
}

impl SessionIo for HeldHttpsIo {
    async fn recv(&mut self) -> Inbound {
        match tokio::time::timeout(HTTPS_SESSION_IDLE_TIMEOUT, self.inbound.recv()).await {
            Ok(Some(frame)) => {
                self.session
                    .received
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                self.session.touch();
                frame
            }
            Ok(None) | Err(_) => Inbound::Closed,
        }
    }

    async fn send(&mut self, frame: String) -> bool {
        if self.session.is_finished() {
            return false;
        }
        self.session.record(frame);
        true
    }
}

/// Registry of held HTTPS fallback sessions, keyed by session ID.
/// Cloneable and shared by every clone of [`WorldWebState`].
#[derive(Clone, Debug, Default)]
pub struct HeldHttpsSessions {
    inner: Arc<Mutex<std::collections::HashMap<String, Arc<HeldHttpsSession>>>>,
}

impl HeldHttpsSessions {
    /// The live session for `id`, if one is held and unfinished.
    pub fn get(&self, id: &str) -> Option<Arc<HeldHttpsSession>> {
        let sessions = self.inner.lock().ok()?;
        sessions
            .get(id)
            .filter(|session| !session.is_finished())
            .cloned()
    }

    /// The held session for `id`, starting its driver on first use.
    /// `None` only when the session ceiling is reached.
    fn get_or_create(&self, hub: &WorldHub, id: &str) -> Option<Arc<HeldHttpsSession>> {
        if let Some(session) = self.get(id) {
            session.touch();
            return Some(session);
        }
        let (inbound_tx, inbound_rx) = tokio::sync::mpsc::channel(128);
        let session = Arc::new(HeldHttpsSession::new(inbound_tx));
        {
            let mut sessions = self.inner.lock().ok()?;
            if let Some(existing) = sessions.get(id).filter(|s| !s.is_finished()) {
                return Some(existing.clone());
            }
            if sessions.len() >= MAX_HELD_HTTPS_SESSIONS {
                return None;
            }
            sessions.insert(id.to_owned(), session.clone());
        }
        let driver_session = session.clone();
        let registry = self.clone();
        let key = id.to_owned();
        let hub = hub.clone();
        tokio::spawn(async move {
            let mut io = HeldHttpsIo {
                inbound: inbound_rx,
                session: driver_session.clone(),
            };
            run_session(&hub, &mut io).await;
            driver_session.finish();
            registry.remove_if_current(&key, &driver_session);
        });
        Some(session)
    }

    fn remove_if_current(&self, id: &str, session: &Arc<HeldHttpsSession>) {
        if let Ok(mut sessions) = self.inner.lock() {
            if sessions.get(id).is_some_and(|held| Arc::ptr_eq(held, session)) {
                sessions.remove(id);
            }
        }
    }
}

/// Routes for the world session bridge; merge into any `Router<S>` with
/// [`WorldWebState`] as the provided state.
pub fn world_routes() -> axum::Router<WorldWebState> {
    world_routes_at("/ws/world")
}

/// Routes for the world session bridge with the live channel bound
/// at `socket` - the [interfaces.web] parameterisation (#2325).
/// Every other route is the shared world API surface, unchanged.
/// Two apps bound at different sockets can be merged into one
/// server (or served side by side) without either seeing the
/// other's channel.
pub fn world_routes_at(socket: &str) -> axum::Router<WorldWebState> {
    world_http_routes().route(socket, axum::routing::get(handler))
}

/// The shared world HTTP surface - invite, metrics, directory and
/// the script-free explore/invite pages - with no live channel.
/// An app whose `[interfaces.web]` section declares no socket still
/// serves these routes; only the websocket bridge is socket-bound
/// (Codex P2 on #3894).
///
/// The HTTPS fallback carrier (#5811 §3.2, #8215) also lives here:
/// `POST /id/session/{id}` batches (client→server) and
/// `GET /id/session/{id}/stream` (SSE server→client). Same frames, same
/// session as the WSS bridge above — degraded timing only.
pub fn world_http_routes() -> axum::Router<WorldWebState> {
    axum::Router::new()
        .route("/api/world/invite", axum::routing::post(invite_handler))
        .route(
            "/api/world/host-view",
            axum::routing::get(host_view_handler),
        )
        .route("/api/world/metrics", axum::routing::get(metrics_handler))
        .merge(super::explore::explore_routes())
        .route(
            "/api/world/directory",
            axum::routing::get(directory_read_handler).post(directory_write_handler),
        )
        .route(
            "/id/session/{id}",
            axum::routing::post(https_session_post_handler),
        )
        .route(
            "/id/session/{id}/stream",
            axum::routing::get(https_session_sse_handler),
        )
}

#[derive(Debug, Deserialize)]
struct HostViewQuery {
    world: Option<String>,
    after: Option<String>,
}

#[derive(Debug, Serialize)]
struct HostViewResponse {
    snapshot: Option<id_worlds::world::WorldSnapshot>,
    view: Option<String>,
    surface: Option<id_core::world_presentation::WorldSurface>,
    records_sequence: u64,
    records: id_worlds::world::Records,
    next_after: Option<String>,
}

/// The uncached records revision: FNV-1a over the canonical
/// (BTreeMap-ordered) JSON encoding, folded to 53 bits so the value
/// survives JSON number round-trips in the browser exactly.
fn hash_records_revision(records: &id_worlds::world::Records) -> u64 {
    let bytes = serde_json::to_vec(records).unwrap_or_default();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash & ((1 << 53) - 1)
}

/// Bounded memo of records revisions, keyed by the published snapshot's
/// `Arc`. `publish_records` swaps the `Arc` only when the records actually
/// change, so `Arc` identity is exact snapshot identity; holding the `Arc`
/// in the cache keeps its allocation alive, so a pointer can never be
/// recycled by a different snapshot while its revision is cached. This is
/// what keeps host-view paging from re-serializing and re-hashing the
/// entire records map on every page (#9104): the full-map hash runs once
/// per published snapshot, not once per request.
struct RecordsRevisionCache {
    entries: Mutex<Vec<(Arc<id_worlds::world::Records>, u64)>>,
}

/// Snapshots whose revisions stay memoized. Host-view paging walks one
/// snapshot at a time; a handful of slots covers interleaved worlds
/// without letting superseded snapshots accumulate.
const MAX_CACHED_RECORDS_REVISIONS: usize = 8;

impl RecordsRevisionCache {
    const fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
        }
    }

    fn revision(&self, records: &Arc<id_worlds::world::Records>) -> u64 {
        self.revision_with(records, hash_records_revision)
    }

    /// `compute` is injectable so tests can count full-map hash runs.
    fn revision_with(
        &self,
        records: &Arc<id_worlds::world::Records>,
        compute: impl Fn(&id_worlds::world::Records) -> u64,
    ) -> u64 {
        if let Some(revision) = self.cached(records) {
            return revision;
        }
        let revision = compute(records);
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((_, cached)) = entries
            .iter()
            .find(|(snapshot, _)| Arc::ptr_eq(snapshot, records))
        {
            return *cached;
        }
        entries.push((Arc::clone(records), revision));
        if entries.len() > MAX_CACHED_RECORDS_REVISIONS {
            entries.remove(0);
        }
        revision
    }

    fn cached(&self, records: &Arc<id_worlds::world::Records>) -> Option<u64> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .find(|(snapshot, _)| Arc::ptr_eq(snapshot, records))
            .map(|(_, revision)| *revision)
    }
}

static RECORDS_REVISIONS: RecordsRevisionCache = RecordsRevisionCache::new();

/// A revision identifying the exact records snapshot, for the host view's
/// cross-page consistency check. The watch channel's event sequence cannot
/// serve: host-originated record changes republish records under an
/// unchanged event sequence (`WorldActor::deliver`), so pages validated
/// against it could silently mix snapshots. The value is the full-map
/// hash in [`hash_records_revision`], computed once per published
/// snapshot and memoized in [`RECORDS_REVISIONS`].
fn records_revision(records: &Arc<id_worlds::world::Records>) -> u64 {
    RECORDS_REVISIONS.revision(records)
}

/// The host view uses the existing admin secret, not a guest capability. It
/// is deliberately an HTTP read so the shared shell frame protocol is unchanged.
async fn host_view_handler(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    Query(query): Query<HostViewQuery>,
) -> Response {
    let Some(hub) = state.hub else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(token) = headers
        .get("x-world-admin-token")
        .and_then(|value| value.to_str().ok())
    else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !hub.admin_ok(token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    // Resolve without the admin creation path: viewing a typo must not create
    // a new world as a side effect.
    let lease = match hub.lease(query.world.as_deref(), None).await {
        Ok(lease) => lease,
        Err(error) => return lease_failure_response(&error),
    };
    let world = lease.service().world();
    let (snapshot, view) = if query.after.is_none() {
        match world.host_view().await {
            Ok((snapshot, view)) => (Some(snapshot), view),
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    } else {
        (None, None)
    };
    let (_, current_records) = world.records();
    let records_sequence = records_revision(&current_records);
    let mut records = id_worlds::world::Records::new();
    let mut used = 0usize;
    let mut last_included = None;
    let mut more = false;
    for (key, value) in current_records.iter() {
        if query
            .after
            .as_deref()
            .is_some_and(|after| key.as_str() <= after)
        {
            continue;
        }
        let size = key.len() + serde_json::to_vec(value).map_or(0, |bytes| bytes.len()) + 8;
        if used + size > id_worlds::world_session::MAX_RECORDS_PAGE_BYTES {
            if records.is_empty() {
                return StatusCode::PAYLOAD_TOO_LARGE.into_response();
            }
            more = true;
            break;
        }
        used += size;
        last_included = Some(key.clone());
        records.insert(key.clone(), value.clone());
    }
    let next_after = more.then_some(last_included).flatten();
    let surface = match view
        .as_deref()
        .map(id_core::world_presentation::parse_surface)
    {
        Some(Ok(surface)) => surface,
        Some(Err(_)) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        None => None,
    };
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(HostViewResponse {
            snapshot,
            view,
            surface,
            records_sequence,
            records,
            next_after,
        }),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub(super) struct DirectoryQuery {
    /// World to read (default world if absent).
    world: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct DirectoryRequest {
    /// World to act on (default world if absent).
    world: Option<String>,
    #[serde(flatten)]
    action: DirectoryAction,
}

async fn metrics_handler(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    let hub = state.hub.ok_or(StatusCode::NOT_FOUND)?;

    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "));

    let token = auth_header.ok_or(StatusCode::UNAUTHORIZED)?;

    // admin_ok checks if the token is correct AND if the admin token is configured.
    if !hub.admin_ok(token) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let lease = hub
        .lease(None, Some(token))
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let handle = lease.service();
    let metrics = handle
        .world()
        .metrics()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut out = String::new();

    let write_counter = |out: &mut String, name: &str, help: &str, value: u64| {
        out.push_str(&format!(
            "# HELP {} {}\n# TYPE {} counter\n{} {}\n",
            name, help, name, name, value
        ));
    };

    let write_gauge = |out: &mut String, name: &str, help: &str, value: u64| {
        out.push_str(&format!(
            "# HELP {} {}\n# TYPE {} gauge\n{} {}\n",
            name, help, name, name, value
        ));
    };

    let write_histogram =
        |out: &mut String, name: &str, help: &str, hist: &id_worlds::world::HistogramSnapshot| {
            out.push_str(&format!(
                "# HELP {} {}\n# TYPE {} histogram\n",
                name, help, name
            ));
            let mut cumulative = 0;
            for (i, &count) in hist.buckets.iter().enumerate() {
                cumulative += count;
                if i < hist.bucket_bounds_us.len() {
                    let bound_sec = hist.bucket_bounds_us[i] as f64 / 1_000_000.0;
                    out.push_str(&format!(
                        "{}_bucket{{le=\"{:.3}\"}} {}\n",
                        name, bound_sec, cumulative
                    ));
                } else {
                    out.push_str(&format!("{}_bucket{{le=\"+Inf\"}} {}\n", name, cumulative));
                }
            }
            out.push_str(&format!(
                "{}_sum {}\n",
                name,
                hist.sum_us as f64 / 1_000_000.0
            ));
            out.push_str(&format!("{}_count {}\n", name, hist.count));
        };

    write_counter(
        &mut out,
        "id_world_commands_total",
        "Actor commands handled",
        metrics.commands_total,
    );
    write_histogram(
        &mut out,
        "id_world_command_latency_seconds",
        "Time spent handling actor commands",
        &metrics.command_latency,
    );
    write_counter(
        &mut out,
        "id_world_journal_appends_total",
        "Journal entries appended",
        metrics.journal_appends_total,
    );
    write_histogram(
        &mut out,
        "id_world_journal_append_latency_seconds",
        "Journal append latency, including the fsync",
        &metrics.journal_append_latency,
    );
    write_counter(
        &mut out,
        "id_world_checkpoints_total",
        "Journal checkpoints completed",
        metrics.checkpoints_total,
    );
    write_histogram(
        &mut out,
        "id_world_checkpoint_duration_seconds",
        "Time spent checkpointing the journal",
        &metrics.checkpoint_duration,
    );
    write_counter(
        &mut out,
        "id_world_frame_bytes_total",
        "Bytes of session frames sent",
        metrics.frame_bytes_total,
    );
    write_gauge(
        &mut out,
        "id_world_actor_queue_depth",
        "Commands waiting in actor queue",
        metrics.actor_queue_depth,
    );
    write_gauge(
        &mut out,
        "id_world_actor_queue_depth_max",
        "Deepest actor queue depth observed",
        metrics.actor_queue_depth_max,
    );
    write_gauge(
        &mut out,
        "id_world_sessions",
        "Live sessions (joined participants)",
        metrics.sessions,
    );

    let mut response = Response::new(axum::body::Body::from(out));
    *response.status_mut() = StatusCode::OK;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("text/plain; version=0.0.4"),
    );
    Ok(response)
}

async fn directory_read_handler(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    method: Method,
    uri: Uri,
    Query(query): Query<DirectoryQuery>,
) -> Response {
    directory_respond(
        state,
        Asked {
            headers: &headers,
            method: &method,
            uri: &uri,
            body: &[],
        },
        query.world,
        DirectoryAction::View,
    )
    .await
}

async fn directory_write_handler(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let request: DirectoryRequest =
        match id_core::json_unique::from_slice_without_duplicate_keys(&body) {
            Ok(request) => request,
            Err(error) => return bad_request(&error.to_string()),
        };
    directory_respond(
        state,
        Asked {
            headers: &headers,
            method: &method,
            uri: &uri,
            body: &body,
        },
        request.world,
        request.action,
    )
    .await
}

/// One HTTP request as the directory sees it: what it presented, and what
/// a signature over it must cover.
struct Asked<'a> {
    headers: &'a HeaderMap,
    method: &'a Method,
    uri: &'a Uri,
    body: &'a [u8],
}

/// The admin token, in `x-world-admin-token`, is read from a header, and the
/// account credential or session, in `authorization: Bearer ...`, too, so
/// neither lands in a URL. A signing key comes from the `x-id-*` headers.
async fn directory_respond(
    state: WorldWebState,
    asked: Asked<'_>,
    world: Option<String>,
    action: DirectoryAction,
) -> Response {
    let Some(hub) = state.hub else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let token = asked
        .headers
        .get("x-world-admin-token")
        .and_then(|value| value.to_str().ok());
    let lease = match hub.lease(world.as_deref(), token).await {
        Ok(lease) => lease,
        Err(error) => return lease_failure_response(&error),
    };
    let caller = match caller_of(&hub, &asked, token) {
        Ok(caller) => caller,
        Err(error) => return refusal_response(&error),
    };
    match lease.service().directory(caller, action).await {
        Ok(outcome) => ([(header::CACHE_CONTROL, "no-store")], Json(outcome)).into_response(),
        Err(error) => refusal_response(&error),
    }
}

fn caller_of(hub: &WorldHub, asked: &Asked<'_>, token: Option<&str>) -> anyhow::Result<Caller> {
    let mut caller = Caller {
        admin: token.is_some_and(|token| hub.admin_ok(token)),
        ..Caller::default()
    };
    if let Some(secret) = asked
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| !value.is_empty())
    {
        let presented = Caller::from_secret(secret);
        caller.credential = presented.credential;
        caller.session = presented.session;
    }
    if let Some(signed) = signed_headers(asked.headers) {
        let target = asked
            .uri
            .path_and_query()
            .map_or_else(|| asked.uri.path(), axum::http::uri::PathAndQuery::as_str);
        caller.key = Some(hub.verify_signed(&signed, asked.method.as_str(), target, asked.body)?);
    }
    Ok(caller)
}

fn signed_headers(headers: &HeaderMap) -> Option<Signed> {
    let text = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    Some(Signed {
        key: text("x-id-key")?,
        at: text("x-id-at")?.parse().ok()?,
        nonce: text("x-id-nonce")?,
        signature: text("x-id-signature")?,
    })
}

pub(super) fn refusal_status(error: &anyhow::Error) -> StatusCode {
    match error.downcast_ref::<Refusal>() {
        Some(Refusal::Unauthenticated(_)) => StatusCode::UNAUTHORIZED,
        Some(Refusal::Forbidden(_)) => StatusCode::FORBIDDEN,
        Some(Refusal::NotFound(_)) => StatusCode::NOT_FOUND,
        Some(Refusal::Conflict(_)) => StatusCode::CONFLICT,
        Some(Refusal::RateLimited(_)) => StatusCode::TOO_MANY_REQUESTS,
        None => StatusCode::BAD_REQUEST,
    }
}

fn refusal_response(error: &anyhow::Error) -> Response {
    // Structured refusal (#2244 P0-A): a rate-limit refusal carries the
    // machine-readable reason and a bounded retry value, in the body
    // and as a `Retry-After` header. The directory limiters behind
    // this surface compute no bucket value of their own, so the abuse
    // contract's floor (`RETRY_FLOOR_MS`) is what is emitted.
    if matches!(
        error.downcast_ref::<Refusal>(),
        Some(Refusal::RateLimited(_))
    ) {
        let retry_ms = id_core::abuse::RETRY_FLOOR_MS;
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, (retry_ms / 1_000).to_string())],
            Json(serde_json::json!({
                "error": format!("{error:#}"),
                "reason": "rate_limited",
                "retry_after_ms": retry_ms,
            })),
        )
            .into_response();
    }
    (
        refusal_status(error),
        Json(serde_json::json!({ "error": format!("{error:#}") })),
    )
        .into_response()
}

fn bad_request(message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({ "error": message })),
    )
        .into_response()
}

async fn invite_handler(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    Json(request): Json<InviteRequest>,
) -> Response {
    let Some(hub) = state.hub else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let supplied = headers
        .get("x-world-admin-token")
        .and_then(|value| value.to_str().ok());
    // A valid admin token may create the world it names.
    let lease = match hub.lease(request.world.as_deref(), supplied).await {
        Ok(lease) => lease,
        Err(error) => return lease_failure_response(&error),
    };
    match lease
        .service()
        .invite(
            supplied,
            request.display_name,
            request.expires_in_secs,
            request.uses,
        )
        .await
    {
        Ok(invite) => Json(invite).into_response(),
        Err(InviteError::InvalidBounds(message)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": message })),
        )
            .into_response(),
        Err(InviteError::Disabled) => StatusCode::NOT_FOUND.into_response(),
        Err(InviteError::Unauthorized) => StatusCode::UNAUTHORIZED.into_response(),
        Err(InviteError::Unavailable) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": "world cannot issue another invite" })),
        )
            .into_response(),
    }
}

async fn handler(State(state): State<WorldWebState>, ws: WebSocketUpgrade) -> Response {
    let Some(hub) = state.hub else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // §3.2 correction (#5811 → #8215): one binary message carries the whole
    // length-prefixed frame (4-byte prefix + payload), so the ceiling is
    // MAX_FRAME_BYTES + 4. The payload limit itself is unchanged.
    // The WSS carrier mode negotiates subprotocol [`WSS_SUBPROTOCOL`]; the
    // schema version stays inside the first ID frames (#5809), never here.
    ws.protocols([WSS_SUBPROTOCOL])
        .max_message_size(MAX_WS_MESSAGE_BYTES)
        .on_upgrade(move |socket| async move {
            let (sender, receiver) = socket.split();
            let mut io = WsIo {
                sender,
                receiver,
                pending: std::collections::VecDeque::new(),
            };
            run_session(&hub, &mut io).await;
        })
}

/// One decoded carrier payload as an inbound unit: UTF-8 JSON stays text
/// (the driver's protocol unit); non-UTF-8 is reported as unsupported so
/// the driver fails it safely, exactly like a malformed client frame.
fn carrier_payload_to_inbound(payload: Vec<u8>) -> Inbound {
    match String::from_utf8(payload) {
        Ok(text) if text.len() <= MAX_FRAME_BYTES => Inbound::Text(text),
        Ok(_) => Inbound::Oversized,
        Err(_) => Inbound::Unsupported,
    }
}

/// Decode one HTTPS POST body into inbound units (#18618). Two forms
/// are accepted: the binary batch of length-prefixed frames (same
/// bytes as the WSS binary messages), and a JSON form
/// `{"frames": ["<frame>", ...]}` carrying the same text frames. The
/// JSON form is selected by content type or by the body's first
/// non-whitespace byte being `{`.
fn decode_https_post(headers: &HeaderMap, body: &Bytes) -> Result<Vec<Inbound>, Response> {
    use super::wss_https::split_post_batch;
    let json_form = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("json"))
        || body
            .iter()
            .find(|byte| !byte.is_ascii_whitespace())
            .is_some_and(|byte| *byte == b'{');
    if json_form {
        #[derive(Deserialize)]
        struct JsonBatch {
            frames: Vec<String>,
        }
        let batch: JsonBatch = serde_json::from_slice(body).map_err(|_| {
            bad_request("malformed JSON frame batch: expected {\"frames\": [\"...\"]}")
        })?;
        if batch.frames.len() > super::wss_https::MAX_FRAMES_PER_POST {
            return Err((
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(serde_json::json!({"error": "too many frames in batch"})),
            )
                .into_response());
        }
        return Ok(batch
            .frames
            .into_iter()
            .map(|text| {
                if text.len() <= MAX_FRAME_BYTES {
                    Inbound::Text(text)
                } else {
                    Inbound::Oversized
                }
            })
            .collect());
    }
    let Some(payloads) = split_post_batch(body) else {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(serde_json::json!({"error": "oversized or malformed batch"})),
        )
            .into_response());
    };
    Ok(payloads
        .into_iter()
        .map(carrier_payload_to_inbound)
        .collect())
}

/// `POST /id/session/{id}` — HTTPS fallback carrier, client→server batch
/// (#5811 §3.2, #8215; held sessions #18618). The session named by
/// `{id}` is held on the server across requests: the first POST starts
/// its driver, later POSTs feed the same session (no re-join, presence
/// survives), and the response is a JSON object with the server→client
/// `frames` this batch produced — replies are journaled by a live
/// driver, never drained from a dead channel, so a batch producing
/// more replies than the old capacity-64 channel held cannot stall.
/// An empty batch is the long-poll form: it returns the next frames
/// the session produces. Auth is the ID session header in the first
/// application frame — no TLS client cert, proxy header, or hostname
/// is read here (invariant 2: TLS is transport encryption only).
async fn https_session_post_handler(
    State(state): State<WorldWebState>,
    Path(session_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(hub) = state.hub.as_ref() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let payloads = match decode_https_post(&headers, &body) {
        Ok(payloads) => payloads,
        Err(response) => return response,
    };
    let Some(session) = state.https_sessions.get_or_create(hub, &session_id) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error": "too many held sessions"})),
        )
            .into_response();
    };
    let start = session.journal_len();
    let long_poll = payloads.is_empty();
    for payload in payloads {
        if !session.feed(payload).await {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({"error": "session has ended"})),
            )
                .into_response();
        }
    }
    let frames = session
        .collect_since(
            start,
            session.fed_count(),
            long_poll,
            HTTPS_POST_QUIESCE,
            HTTPS_POST_COLLECT_MAX,
        )
        .await;
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "frames": frames,
            "finished": session.is_finished(),
        })),
    )
        .into_response()
}

/// `GET /id/session/{id}/stream` — HTTPS fallback carrier, server→client
/// SSE stream (#5811 §4.1: SSE is one-way streaming; client→server stays
/// POST; held sessions #18618). Every journaled frame is delivered as
/// one SSE event whose `id` is its journal sequence; a reconnecting
/// client sends `Last-Event-ID` and the stream resumes right after
/// that frame — the session is never renumbered. A keepalive comment
/// is emitted about every 15 seconds while the stream is idle, and
/// the stream ends when the session does, after the journal drains.
async fn https_session_sse_handler(
    State(state): State<WorldWebState>,
    Path(session_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if state.hub.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = state.https_sessions.get(&session_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    session.touch();
    // Last-Event-ID carries the last journal sequence the client saw
    // (ids are 1-based); the next frame to send is that index.
    let resume_after: u64 = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0);
    // One watcher for the stream's life: subscribing per step could
    // miss the push that lands between the journal check and the
    // subscribe, stalling the tail until the keepalive.
    let watcher = session.journal_len.subscribe();
    let stream = futures::stream::unfold(
        (session, resume_after, watcher),
        |(session, next, mut watcher)| async move {
            loop {
                if let Some(frame) = session.frame_at(next) {
                    let event = Event::default()
                        .id((next + 1).to_string())
                        .data(frame);
                    return Some((Ok::<Event, axum::Error>(event), (session, next + 1, watcher)));
                }
                if session.is_finished() {
                    return None;
                }
                match tokio::time::timeout(HTTPS_SSE_KEEPALIVE, watcher.changed()).await {
                    Ok(Ok(())) => continue,
                    Ok(Err(_)) => return None,
                    Err(_) => {
                        let event = Event::default().comment("keepalive");
                        return Some((Ok::<Event, axum::Error>(event), (session, next, watcher)));
                    }
                }
            }
        },
    );
    Sse::new(stream).into_response()
}

struct WsIo {
    sender: SplitSink<WebSocket, Message>,
    receiver: SplitStream<WebSocket>,
    /// Decoded text payloads from one multi-frame binary message, queued
    /// because [`SessionIo::recv`] yields a single inbound unit per call.
    pending: std::collections::VecDeque<Inbound>,
}

impl SessionIo for WsIo {
    async fn recv(&mut self) -> Inbound {
        if let Some(next) = self.pending.pop_front() {
            return next;
        }
        loop {
            match self.receiver.next().await {
                Some(Ok(Message::Text(text))) if text.len() <= MAX_FRAME_BYTES => {
                    return Inbound::Text(text.to_string());
                }
                Some(Ok(Message::Text(_))) => return Inbound::Oversized,
                Some(Ok(Message::Binary(bytes))) => {
                    // WSS carrier mode (record §3.3): one binary message
                    // carries whole length-prefixed frames. Decode with
                    // the shared codec; anything malformed or oversized
                    // is a defined session error, never a panic.
                    if bytes.len() > MAX_WS_MESSAGE_BYTES {
                        return Inbound::Oversized;
                    }
                    match decode_carrier_message(&bytes) {
                        Some(mut payloads) if !payloads.is_empty() => {
                            let first = payloads.remove(0);
                            for payload in payloads {
                                self.pending.push_back(carrier_payload_to_inbound(payload));
                            }
                            return carrier_payload_to_inbound(first);
                        }
                        _ => return Inbound::Oversized,
                    }
                }
                Some(Ok(Message::Ping(payload))) => {
                    if self.sender.send(Message::Pong(payload)).await.is_err() {
                        return Inbound::Closed;
                    }
                }
                Some(Ok(Message::Pong(_))) => {}
                Some(Ok(Message::Close(_)) | Err(_)) | None => return Inbound::Closed,
            }
        }
    }

    async fn send(&mut self, frame: String) -> bool {
        self.sender.send(Message::Text(frame.into())).await.is_ok()
    }

    fn supports_bytes(&self) -> bool {
        true
    }

    async fn send_bytes(&mut self, frame: Vec<u8>) -> bool {
        self.sender
            .send(Message::Binary(frame.into()))
            .await
            .is_ok()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::{body::Body, http::Request};
    use ed25519_dalek::SigningKey;
    use id_worlds::world::{
        JoinCapability, Participant, WorldCore, WorldHandle, WorldLimits, WorldProgram,
    };
    use id_worlds::world_session::WorldService;

    use id_directory::directory_auth::sign_request;

    use tokio_tungstenite::tungstenite::Message as ClientMessage;
    use tower::ServiceExt as _;

    fn lobby() -> WorldHandle {
        WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap())
    }

    fn app(world: Option<WorldHandle>, admin_token: Option<&str>) -> axum::Router {
        world_routes().with_state(WorldWebState {
            https_sessions: HeldHttpsSessions::default(),
            hub: world.map(|world| {
                WorldHub::single(WorldService::new(world, admin_token.map(str::to_owned)))
            }),
            cookie_secure: false,
        })
    }

    fn invite_request(auth: Option<&str>) -> Request<Body> {
        invite_body(auth, r#"{"display_name":"guest"}"#)
    }

    fn invite_body(auth: Option<&str>, body: &str) -> Request<Body> {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/world/invite")
            .header("content-type", "application/json");
        if let Some(auth) = auth {
            builder = builder.header("x-world-admin-token", auth);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    #[tokio::test]
    async fn invite_bounds_are_checked_after_the_admin_secret() {
        let router = app(Some(lobby()), Some("s3cret"));
        for body in [
            r#"{"display_name":"g","expires_in_secs":0}"#,
            r#"{"display_name":"g","expires_in_secs":2592001}"#,
            r#"{"display_name":"g","uses":0}"#,
        ] {
            let response = router
                .clone()
                .oneshot(invite_body(Some("s3cret"), body))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body}");
        }
        let response = router
            .clone()
            .oneshot(invite_body(
                Some("wrong"),
                r#"{"display_name":"g","uses":0}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let response = router
            .oneshot(invite_body(
                Some("s3cret"),
                r#"{"display_name":"g","expires_in_secs":3600,"uses":2}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Oracle (#1067 F12.10 storage-boundary slice): a hub lease
    /// failure answers distinctly per cause — the global ceilings
    /// stay 503, a per-account storage refusal is 507 carrying the
    /// quota message, and anything else (unknown world included) is
    /// 404. Before this slice the quota arm did not exist and a
    /// refused account read as "no such world".
    #[tokio::test]
    async fn lease_failures_answer_storage_quota_with_507() {
        for (error, status) in [
            (ResolveError::Busy, StatusCode::SERVICE_UNAVAILABLE),
            (ResolveError::TooManyWorlds, StatusCode::SERVICE_UNAVAILABLE),
            (ResolveError::UnknownWorld, StatusCode::NOT_FOUND),
            (ResolveError::InvalidName, StatusCode::NOT_FOUND),
            (ResolveError::Unavailable, StatusCode::NOT_FOUND),
        ] {
            assert_eq!(lease_failure_response(&error).status(), status);
        }
        let response = lease_failure_response(&ResolveError::StorageQuota);
        assert_eq!(response.status(), StatusCode::INSUFFICIENT_STORAGE);
        let body = axum::body::to_bytes(response.into_body(), 64 << 10)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"], ResolveError::StorageQuota.message());
    }

    /// #9104 regression: paging a multi-page records set must not re-run
    /// the full-map revision hash per page. The counting oracle wraps the
    /// real hash and tallies invocations across five simulated page
    /// requests against one published snapshot.
    #[test]
    fn records_revision_is_computed_once_per_snapshot_across_pages() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        // A records set far beyond one 768 KiB page: 200 entries with
        // 8 KiB values (~1.6 MiB serialized).
        let mut records = id_worlds::world::Records::new();
        for index in 0..200 {
            records.insert(
                format!("key-{index:04}"),
                serde_json::Value::String("x".repeat(8192)),
            );
        }
        let snapshot = Arc::new(records);
        let cache = RecordsRevisionCache::new();
        let computations = AtomicUsize::new(0);
        let counting_hash = |records: &id_worlds::world::Records| {
            computations.fetch_add(1, Ordering::SeqCst);
            hash_records_revision(records)
        };
        let expected = hash_records_revision(&snapshot);
        for _page in 0..5 {
            assert_eq!(cache.revision_with(&snapshot, &counting_hash), expected);
        }
        assert_eq!(computations.load(Ordering::SeqCst), 1);

        // Change detection: a changed records set is a new snapshot and
        // must produce a new revision (exactly one more computation).
        let mut changed = (*snapshot).clone();
        changed.insert(
            "key-0200".to_owned(),
            serde_json::Value::String("y".repeat(8192)),
        );
        let changed = Arc::new(changed);
        let changed_revision = cache.revision_with(&changed, &counting_hash);
        assert_ne!(changed_revision, expected);
        assert_eq!(changed_revision, hash_records_revision(&changed));
        assert_eq!(computations.load(Ordering::SeqCst), 2);
    }

    /// The revision memo must not accumulate superseded snapshots.
    #[test]
    fn records_revision_cache_is_bounded() {
        let cache = RecordsRevisionCache::new();
        for index in 0..(MAX_CACHED_RECORDS_REVISIONS + 4) {
            let mut records = id_worlds::world::Records::new();
            records.insert(format!("key-{index}"), serde_json::Value::Null);
            cache.revision(&Arc::new(records));
        }
        assert!(cache.entries.lock().unwrap().len() <= MAX_CACHED_RECORDS_REVISIONS);
    }

    #[tokio::test]
    async fn host_view_requires_admin_and_does_not_register_a_guest() {
        struct HostViewerProgram;
        impl WorldProgram for HostViewerProgram {
            fn view(&mut self, viewer: &Participant) -> anyhow::Result<Option<String>> {
                Ok(Some(viewer.display_name.clone()))
            }
        }
        let core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        let world = WorldHandle::spawn_with_program(core, Box::new(HostViewerProgram));
        let router = app(Some(world), Some("s3cret"));
        for request in [
            Request::get("/api/world/host-view")
                .body(Body::empty())
                .unwrap(),
            Request::get("/api/world/host-view")
                .header("x-world-admin-token", "wrong")
                .body(Body::empty())
                .unwrap(),
        ] {
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }

        let response = router
            .oneshot(
                Request::get("/api/world/host-view")
                    .header("x-world-admin-token", "s3cret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["snapshot"]["participants"], serde_json::json!([]));
        assert!(value["snapshot"]["active_module_hash"].is_null());
        assert_eq!(value["view"], "Host");
        assert_eq!(value["records"], serde_json::json!({}));
    }

    fn directory_request(
        method: &str,
        admin: Option<&str>,
        credential: Option<&str>,
        body: &str,
    ) -> Request<Body> {
        let mut builder = Request::builder()
            .method(method)
            .uri("/api/world/directory")
            .header("content-type", "application/json");
        if let Some(admin) = admin {
            builder = builder.header("x-world-admin-token", admin);
        }
        if let Some(credential) = credential {
            builder = builder.header("authorization", format!("Bearer {credential}"));
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn body_json(response: Response) -> serde_json::Value {
        let body = axum::body::to_bytes(response.into_body(), 65536)
            .await
            .unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    #[tokio::test]
    async fn the_directory_is_signed_up_to_and_read_over_http() {
        let router = app(Some(lobby()), Some("s3cret"));
        let signed = router
            .clone()
            .oneshot(directory_request(
                "POST",
                None,
                None,
                r#"{"action":"sign_up","name":"Ada"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(signed.status(), StatusCode::OK);
        let signed = body_json(signed).await;
        let credential = signed["credential"].as_str().unwrap().to_owned();
        let ada = signed["view"]["viewer"].as_str().unwrap().to_owned();

        let anonymous = body_json(
            router
                .clone()
                .oneshot(directory_request("GET", None, None, ""))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(anonymous["view"]["viewer"], "anonymous");
        assert_eq!(anonymous["view"]["accounts"][0]["name"], "Ada");
        assert!(anonymous["view"]["accounts"][0]["verified"].is_null());

        let admin = body_json(
            router
                .clone()
                .oneshot(directory_request("GET", Some("s3cret"), None, ""))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(admin["view"]["viewer"], "admin");
        assert_eq!(admin["view"]["accounts"][0]["verified"], false);

        let own = body_json(
            router
                .clone()
                .oneshot(directory_request("GET", None, Some(&credential), ""))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(own["view"]["viewer"], ada);

        let refused = router
            .oneshot(directory_request("GET", None, Some("acct.nobody.00"), ""))
            .await
            .unwrap();
        assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    }

    async fn act(router: &axum::Router, credential: Option<&str>, body: &str) -> Response {
        router
            .clone()
            .oneshot(directory_request("POST", None, credential, body))
            .await
            .unwrap()
    }

    async fn view_as(router: &axum::Router, credential: Option<&str>) -> serde_json::Value {
        let response = router
            .clone()
            .oneshot(directory_request("GET", None, credential, ""))
            .await
            .unwrap();
        body_json(response).await["view"].clone()
    }

    fn named<'a>(list: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
        list.as_array()
            .unwrap()
            .iter()
            .find(|item| item["name"] == name)
            .unwrap()
    }

    async fn signed_up(router: &axum::Router, name: &str) -> (String, String) {
        let signed = body_json(
            act(
                router,
                None,
                &format!(r#"{{"action":"sign_up","name":"{name}"}}"#),
            )
            .await,
        )
        .await;
        (
            signed["credential"].as_str().unwrap().to_owned(),
            signed["view"]["viewer"].as_str().unwrap().to_owned(),
        )
    }

    #[tokio::test]
    async fn groups_are_managed_and_their_levels_gate_each_change_over_http() {
        let router = app(Some(lobby()), Some("s3cret"));
        let (ada_key, _) = signed_up(&router, "Ada").await;
        let (bo_key, bo_id) = signed_up(&router, "Bo").await;

        let created = act(
            &router,
            Some(&ada_key),
            r#"{"action":"create_group","name":"Club","description":"","scopes":[]}"#,
        )
        .await;
        assert_eq!(created.status(), StatusCode::OK);
        let ada_view = view_as(&router, Some(&ada_key)).await;
        let club = named(&ada_view["groups"], "Club")["id"].as_u64().unwrap();

        let added = act(
            &router,
            Some(&ada_key),
            &format!(
                r#"{{"action":"set_member","group":{club},"member":{{"kind":"account","id":"{bo_id}"}},"level":"read"}}"#
            ),
        )
        .await;
        assert_eq!(added.status(), StatusCode::OK);

        let bo_view = view_as(&router, Some(&bo_key)).await;
        let seen = named(&bo_view["groups"], "Club");
        assert_eq!(seen["level"], "read");
        assert!(seen["members"].as_array().is_some_and(|m| !m.is_empty()));

        let renamed = act(
            &router,
            Some(&bo_key),
            &format!(
                r#"{{"action":"update_group","group":{club},"name":"Renamed","description":"","scopes":[]}}"#
            ),
        )
        .await;
        assert_eq!(renamed.status(), StatusCode::FORBIDDEN);
        let public = act(
            &router,
            Some(&bo_key),
            &format!(r#"{{"action":"set_public","group":{club},"public":true}}"#),
        )
        .await;
        assert_eq!(public.status(), StatusCode::FORBIDDEN);

        let anonymous_before = view_as(&router, None).await;
        assert_eq!(
            *anonymous_before["groups"].as_array().unwrap(),
            [] as [serde_json::Value; 0]
        );

        let made_public = act(
            &router,
            Some(&ada_key),
            &format!(r#"{{"action":"set_public","group":{club},"public":true}}"#),
        )
        .await;
        assert_eq!(made_public.status(), StatusCode::OK);
        let anonymous = view_as(&router, None).await;
        let open = named(&anonymous["groups"], "Club");
        assert_eq!(open["public"], true);
        assert!(open["members"].is_null());

        let deleted = act(
            &router,
            Some(&ada_key),
            &format!(r#"{{"action":"delete_group","group":{club}}}"#),
        )
        .await;
        assert_eq!(deleted.status(), StatusCode::OK);
        let after = view_as(&router, None).await;
        assert_eq!(
            *after["groups"].as_array().unwrap(),
            [] as [serde_json::Value; 0]
        );
    }

    #[tokio::test]
    async fn friend_requests_are_sent_accepted_and_ended_over_http() {
        let router = app(Some(lobby()), Some("s3cret"));
        let (ada_key, ada_id) = signed_up(&router, "Ada").await;
        let (bo_key, bo_id) = signed_up(&router, "Bo").await;
        let request = format!(r#"{{"action":"request_friend","to":"{bo_id}"}}"#);

        let anonymous = act(&router, None, &request).await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

        let asked = act(&router, Some(&ada_key), &request).await;
        assert_eq!(asked.status(), StatusCode::OK);
        let bo_view = view_as(&router, Some(&bo_key)).await;
        assert_eq!(
            named(&bo_view["accounts"], "Bo")["incoming"],
            serde_json::json!([ada_id])
        );
        let ada_view = view_as(&router, Some(&ada_key)).await;
        assert_eq!(
            named(&ada_view["accounts"], "Ada")["outgoing"],
            serde_json::json!([bo_id])
        );

        let accepted = act(
            &router,
            Some(&bo_key),
            &format!(r#"{{"action":"accept_friend","from":"{ada_id}"}}"#),
        )
        .await;
        assert_eq!(accepted.status(), StatusCode::OK);
        let ada_view = view_as(&router, Some(&ada_key)).await;
        assert_eq!(
            named(&ada_view["accounts"], "Ada")["friends"],
            serde_json::json!([bo_id])
        );
        let bo_view = view_as(&router, Some(&bo_key)).await;
        assert_eq!(
            named(&bo_view["accounts"], "Bo")["friends"],
            serde_json::json!([ada_id])
        );

        let ended = act(
            &router,
            Some(&ada_key),
            &format!(r#"{{"action":"remove_friend","other":"{bo_id}"}}"#),
        )
        .await;
        assert_eq!(ended.status(), StatusCode::OK);
        let bo_view = view_as(&router, Some(&bo_key)).await;
        assert_eq!(
            named(&bo_view["accounts"], "Bo")["friends"],
            serde_json::json!([])
        );
    }

    fn signed_directory_request(key: &SigningKey, nonce: &str, body: &str) -> Request<Body> {
        let at = id_core::time::unix_ms();
        let signed = sign_request(
            key,
            "POST",
            "/api/world/directory",
            body.as_bytes(),
            at,
            nonce,
        )
        .unwrap();
        Request::builder()
            .method("POST")
            .uri("/api/world/directory")
            .header("content-type", "application/json")
            .header("x-id-key", signed.key)
            .header("x-id-at", signed.at.to_string())
            .header("x-id-nonce", signed.nonce)
            .header("x-id-signature", signed.signature)
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    #[tokio::test]
    async fn a_directory_request_with_a_duplicated_key_is_refused() {
        // A lenient decode would act on the key's last value (#8794).
        let router = app(Some(lobby()), None);
        let key = SigningKey::from_bytes(&[9; 32]);
        let response = router
            .oneshot(signed_directory_request(
                &key,
                "n-dup",
                r#"{"action":"view","x":1,"x":2}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn a_signed_key_signs_up_and_opens_a_session_that_reads_as_its_account() {
        let router = app(Some(lobby()), None);
        let key = SigningKey::from_bytes(&[8; 32]);
        let id = id_worlds::world::hex_encode(&key.verifying_key().to_bytes());

        let signed_up = router
            .clone()
            .oneshot(signed_directory_request(
                &key,
                "n-up",
                r#"{"action":"sign_up_key","name":"Kay"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(signed_up.status(), StatusCode::OK);

        let replay = router
            .clone()
            .oneshot(signed_directory_request(
                &key,
                "n-up",
                r#"{"action":"view"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);

        let opened = body_json(
            router
                .clone()
                .oneshot(signed_directory_request(
                    &key,
                    "n-open",
                    r#"{"action":"open_session"}"#,
                ))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(opened["view"]["viewer"], id);
        let session = opened["session"].as_str().unwrap().to_owned();
        assert!(session.starts_with("sess."));

        let read = body_json(
            router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/world/directory")
                        .header("authorization", format!("Bearer {session}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(read["view"]["viewer"], id);
    }

    /// Read the one code in the outbox, then remove the file so the next mail is alone.
    fn mailed_code(dir: &std::path::Path) -> String {
        let mut codes = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            std::fs::remove_file(&path).unwrap();
            codes.extend(
                text.split(|c: char| !c.is_ascii_digit())
                    .filter(|run| run.len() == 6)
                    .map(str::to_owned),
            );
        }
        assert_eq!(codes.len(), 1, "exactly one code is mailed");
        codes.remove(0)
    }

    #[tokio::test]
    async fn a_mailed_code_confirms_an_address_and_signs_in_over_http() {
        let dir = std::env::temp_dir().join(format!(
            "id-mail-http-{}-{}",
            std::process::id(),
            id_core::time::unix_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let service = WorldService::new(lobby(), None).with_mail(std::sync::Arc::new(
            id_directory::directory_mail::OutboxSink::new(dir.clone()),
        ));
        let router = world_routes().with_state(WorldWebState {
            https_sessions: HeldHttpsSessions::default(),
            hub: Some(WorldHub::single(service)),
            cookie_secure: false,
        });

        let signed = body_json(
            router
                .clone()
                .oneshot(directory_request(
                    "POST",
                    None,
                    None,
                    r#"{"action":"sign_up","name":"Ada"}"#,
                ))
                .await
                .unwrap(),
        )
        .await;
        let credential = signed["credential"].as_str().unwrap().to_owned();
        let account = signed["view"]["viewer"].clone();

        let added = router
            .clone()
            .oneshot(directory_request(
                "POST",
                None,
                Some(&credential),
                r#"{"action":"add_email","address":"ada@example.test"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(added.status(), StatusCode::OK);
        assert_eq!(body_json(added).await["mailed"], true);
        let code = mailed_code(&dir);
        let confirmed = router
            .clone()
            .oneshot(directory_request(
                "POST",
                None,
                Some(&credential),
                &format!(
                    r#"{{"action":"confirm_email","address":"ada@example.test","code":"{code}"}}"#
                ),
            ))
            .await
            .unwrap();
        assert_eq!(confirmed.status(), StatusCode::OK);

        let requested = router
            .clone()
            .oneshot(directory_request(
                "POST",
                None,
                None,
                r#"{"action":"sign_in_email","address":"ada@example.test"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(body_json(requested).await["mailed"], true);
        let code = mailed_code(&dir);
        let signed_in = router
            .clone()
            .oneshot(directory_request(
                "POST",
                None,
                None,
                &format!(
                    r#"{{"action":"confirm_sign_in","address":"ada@example.test","code":"{code}"}}"#
                ),
            ))
            .await
            .unwrap();
        assert_eq!(signed_in.status(), StatusCode::OK);
        let session = body_json(signed_in).await["session"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(session.starts_with("sess."));

        let as_session = body_json(
            router
                .oneshot(directory_request("GET", None, Some(&session), ""))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(as_session["view"]["viewer"], account);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn invite_requires_the_admin_secret_header() {
        let router = app(Some(lobby()), Some("s3cret"));
        for auth in [None, Some("wrong"), Some("Bearer s3cret"), Some("")] {
            let response = router.clone().oneshot(invite_request(auth)).await.unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }
        let response = router
            .oneshot(invite_request(Some("s3cret")))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(json["capability"].as_str().is_some_and(|c| !c.is_empty()));
        assert_eq!(json["display_name"], "guest");
    }

    #[tokio::test]
    async fn invite_is_disabled_without_admin_secret_or_world() {
        for router in [app(Some(lobby()), None), app(None, Some("s3cret"))] {
            let response = router
                .oneshot(invite_request(Some("s3cret")))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
        }
    }

    /// #8215: the HTTPS fallback carrier is routed — a length-prefixed
    /// batch POST drives the same session driver and answers its frames,
    /// while an oversized batch is refused without touching a session.
    #[tokio::test]
    async fn https_fallback_batch_is_routed_and_bounded() {
        use crate::wss_https::encode_carrier_frame;
        let router = app(Some(lobby()), Some("s3cret"));
        let batch = encode_carrier_frame(br#"{"type":"join","capability":"bad"}"#).unwrap();
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/id/session/sess.test")
                    .header("content-type", "application/octet-stream")
                    .body(Body::from(batch))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let oversized = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/id/session/sess.test")
                    .header("content-type", "application/octet-stream")
                    .body(Body::from(u32::MAX.to_be_bytes().to_vec()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }

    /// POST one JSON-form batch to a held HTTPS session and return the
    /// parsed response body (#18618).
    async fn post_session(
        router: &axum::Router,
        session: &str,
        body: serde_json::Value,
    ) -> serde_json::Value {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/id/session/{session}"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        body_json(response).await
    }

    fn frames_of(response: &serde_json::Value) -> Vec<serde_json::Value> {
        response["frames"]
            .as_array()
            .expect("response carries a frames array")
            .iter()
            .map(|frame| serde_json::from_str(frame.as_str().expect("frame is text")).unwrap())
            .collect()
    }

    #[tokio::test]
    async fn https_fallback_session_is_held_across_posts() {
        let world = lobby();
        let (_, alice) = world
            .issue("alice".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let router = app(Some(world), Some("admin"));

        // First POST joins (JSON form beside the binary batch).
        let joined = post_session(
            &router,
            "held.1",
            serde_json::json!({"frames": [join(&alice, None).to_string()]}),
        )
        .await;
        let frames = frames_of(&joined);
        assert_eq!(frames[0]["type"], "snapshot", "{frames:?}");
        assert_eq!(joined["finished"], false);

        // Second POST sends input with no re-join: only a held session
        // answers a chat with the event broadcast.
        let chatted = post_session(
            &router,
            "held.1",
            serde_json::json!({"frames": [r#"{"type":"chat","text":"hello held"}"#]}),
        )
        .await;
        let frames = frames_of(&chatted);
        assert!(
            frames
                .iter()
                .any(|frame| frame["type"] == "event" && frame.to_string().contains("hello held")),
            "chat over the held session broadcasts back: {frames:?}"
        );

        // A different session id is a different session: chat first is
        // refused by the driver, exactly like a bad first WS frame.
        let stranger = post_session(
            &router,
            "held.2",
            serde_json::json!({"frames": [r#"{"type":"chat","text":"x"}"#]}),
        )
        .await;
        let frames = frames_of(&stranger);
        assert_eq!(frames[0]["type"], "error", "{frames:?}");
        assert_eq!(stranger["finished"], true);
    }

    #[tokio::test]
    async fn https_fallback_replies_do_not_stall_past_the_old_channel_capacity() {
        // The pre-#18618 shape drained replies from a capacity-64
        // channel after the session ended; a run producing more than
        // 64 replies stalled. Held sessions journal replies from a
        // live driver, so 80 event replies all arrive.
        let world = lobby();
        let (_, alice) = world
            .issue("alice".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let router = app(Some(world), Some("admin"));
        post_session(
            &router,
            "held.bulk",
            serde_json::json!({"frames": [join(&alice, None).to_string()]}),
        )
        .await;
        // The oracle is the stall, not an exact event count: a client
        // flooding its own session can outrun the world broadcast, and
        // the driver then resyncs it with a snapshot instead of the
        // missed event frames (the Lagged branch — every carrier's
        // behavior). What the old one-shot shape could not do is
        // deliver more than the dead channel's 64 replies at all.
        let mut frames_seen: Vec<serde_json::Value> = Vec::new();
        for batch in 0..5 {
            let frames: Vec<String> = (0..16)
                .map(|i| format!(r#"{{"type":"chat","text":"bulk {batch} {i}"}}"#))
                .collect();
            let response =
                post_session(&router, "held.bulk", serde_json::json!({"frames": frames})).await;
            frames_seen.extend(frames_of(&response));
        }
        // Sweep any in-flight replies with long-poll POSTs.
        for _ in 0..10 {
            let response =
                post_session(&router, "held.bulk", serde_json::json!({"frames": []})).await;
            let swept = frames_of(&response);
            if swept.is_empty() {
                break;
            }
            frames_seen.extend(swept);
        }
        let events = frames_seen
            .iter()
            .filter(|frame| frame["type"] == "event")
            .count();
        assert!(
            frames_seen.len() > 64,
            "more replies than the old capacity-64 drain ever delivered: {} frames",
            frames_seen.len()
        );
        assert!(
            events >= 40,
            "most chats arrive as event frames (the rest resync by snapshot): {events}"
        );
        assert!(
            frames_seen
                .iter()
                .any(|frame| frame.to_string().contains("bulk 4 15")),
            "the final chat is delivered (event or snapshot), so state converged"
        );
    }

    /// Minimal raw HTTP/1.1 client for the SSE test: hyper's streamed
    /// responses cannot be read through `oneshot` to a predicate.
    struct RawHttp {
        stream: tokio::net::TcpStream,
        buffered: Vec<u8>,
    }

    impl RawHttp {
        async fn request(addr: std::net::SocketAddr, request: &str) -> Self {
            use tokio::io::AsyncWriteExt as _;
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(request.as_bytes()).await.unwrap();
            Self {
                stream,
                buffered: Vec::new(),
            }
        }

        async fn read_until(&mut self, needle: &str) -> String {
            use tokio::io::AsyncReadExt as _;
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
            loop {
                let text = String::from_utf8_lossy(&self.buffered).into_owned();
                if text.contains(needle) {
                    return text;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "timed out waiting for {needle:?}; got: {text}"
                );
                let mut chunk = [0u8; 4096];
                let read = tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    self.stream.read(&mut chunk),
                )
                .await
                .expect("read timed out")
                .unwrap();
                assert!(read > 0, "stream closed waiting for {needle:?}");
                self.buffered.extend_from_slice(&chunk[..read]);
            }
        }
    }

    fn sse_event_ids(text: &str) -> Vec<u64> {
        text.lines()
            .filter_map(|line| line.strip_prefix("id: "))
            .filter_map(|id| id.trim().parse().ok())
            .collect()
    }

    #[tokio::test]
    async fn https_fallback_sse_streams_with_ids_and_resumes() {
        let world = lobby();
        let (_, alice) = world
            .issue("alice".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let addr = serve(app(Some(world), Some("admin"))).await;

        // Join over a raw POST so the whole flow is the HTTPS carrier.
        let join_body = serde_json::json!({"frames": [join(&alice, None).to_string()]}).to_string();
        let mut post = RawHttp::request(
            addr,
            &format!(
                "POST /id/session/sse.1 HTTP/1.1\r\nhost: {addr}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{join_body}",
                join_body.len()
            ),
        )
        .await;
        let posted = post.read_until("snapshot").await;
        assert!(posted.contains("\"frames\""), "join answers: {posted}");
        drop(post);

        // The stream replays the journal from the start, ids attached.
        let mut stream = RawHttp::request(
            addr,
            &format!(
                "GET /id/session/sse.1/stream HTTP/1.1\r\nhost: {addr}\r\nconnection: close\r\n\r\n"
            ),
        )
        .await;
        let replayed = stream.read_until("snapshot").await;
        let seen = sse_event_ids(&replayed);
        assert_eq!(seen.first(), Some(&1), "journal ids are 1-based: {replayed}");
        let last_seen = *seen.last().unwrap();
        drop(stream);

        // New input over POST, then resume after `last_seen`: the first
        // event off the resumed stream is the chat, with the next id.
        let chat_body =
            serde_json::json!({"frames": [r#"{"type":"chat","text":"over sse"}"#]}).to_string();
        let mut post = RawHttp::request(
            addr,
            &format!(
                "POST /id/session/sse.1 HTTP/1.1\r\nhost: {addr}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{chat_body}",
                chat_body.len()
            ),
        )
        .await;
        post.read_until("over sse").await;
        drop(post);

        let mut resumed = RawHttp::request(
            addr,
            &format!(
                "GET /id/session/sse.1/stream HTTP/1.1\r\nhost: {addr}\r\nlast-event-id: {last_seen}\r\nconnection: close\r\n\r\n"
            ),
        )
        .await;
        let tail = resumed.read_until("over sse").await;
        assert_eq!(
            sse_event_ids(&tail).first(),
            Some(&(last_seen + 1)),
            "resume continues the journal, never renumbers: {tail}"
        );
    }

    #[tokio::test]
    async fn https_carrier_replays_the_terminal_shell_transcript() {
        // The shell contract's recorded terminal session
        // (contract/sessions/terminal.jsonl) replays over the HTTPS
        // carrier: its client frames go in over held-session POSTs and
        // the server answers with the transcript's server frame types
        // in order. Only the placeholder capability is substituted.
        let world = lobby();
        let (_, alice) = world
            .issue("alice".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let router = app(Some(world), Some("admin"));
        let transcript = include_str!("../../../contract/sessions/terminal.jsonl");
        let mut client_frames = Vec::new();
        let mut expected_server_types = Vec::new();
        for line in transcript.lines() {
            let entry: serde_json::Value = serde_json::from_str(line).unwrap();
            match entry["from"].as_str() {
                Some("client") => client_frames.push(entry["frame"].clone()),
                Some("server") => expected_server_types.push(
                    entry["frame"]["type"]
                        .as_str()
                        .expect("server frame names a type")
                        .to_owned(),
                ),
                _ => panic!("transcript line without a side: {line}"),
            }
        }
        let mut received_types: Vec<String> = Vec::new();
        for mut frame in client_frames {
            if frame["type"] == "join" {
                frame["capability"] = serde_json::json!(alice.expose());
            }
            let response = post_session(
                &router,
                "held.transcript",
                serde_json::json!({"frames": [frame.to_string()]}),
            )
            .await;
            received_types.extend(
                frames_of(&response)
                    .iter()
                    .map(|frame| frame["type"].as_str().unwrap_or_default().to_owned()),
            );
        }
        // Views ride the driver's coalescing window, so they can land
        // a beat after the resize POST's own collection closes; sweep
        // with long-poll POSTs until the view class shows up.
        for _ in 0..5 {
            if received_types.iter().any(|kind| kind == "view") {
                break;
            }
            let response = post_session(
                &router,
                "held.transcript",
                serde_json::json!({"frames": []}),
            )
            .await;
            received_types.extend(
                frames_of(&response)
                    .iter()
                    .map(|frame| frame["type"].as_str().unwrap_or_default().to_owned()),
            );
        }
        // The transcript's server side opens with a snapshot and
        // answers the resize with views of its recorded Harbor scene;
        // the lobby world has no such program, so the replay check is
        // the carrier-level contract: the join is answered first with
        // the transcript's first server type (snapshot) and the view
        // class the transcript promises does arrive over this carrier.
        assert_eq!(
            received_types.first().map(String::as_str),
            expected_server_types.first().map(String::as_str),
            "join over HTTPS is answered like the transcript: {received_types:?}"
        );
        assert!(
            received_types.iter().any(|kind| kind == "view"),
            "the transcript's view answers arrive over HTTPS too: {received_types:?}"
        );
    }

    #[tokio::test]
    async fn admin_secret_is_redacted_from_world_service_debug() {
        let service = WorldService::new(lobby(), Some("never-print-me".to_owned()));
        let printed = format!("{service:?}");
        assert!(printed.contains("REDACTED"));
        assert!(!printed.contains("never-print-me"));
    }

    type Client = tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >;

    async fn serve(router: axum::Router) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        addr
    }

    async fn connect(addr: std::net::SocketAddr, join: serde_json::Value) -> Client {
        let (mut client, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world"))
            .await
            .unwrap();
        client
            .send(ClientMessage::Text(join.to_string().into()))
            .await
            .unwrap();
        client
    }

    async fn next_frame(client: &mut Client) -> Option<serde_json::Value> {
        // An upload takes several seconds in a debug build, so 5 s was too
        // tight. The deadline still bounds a real hang.
        let next = tokio::time::timeout(std::time::Duration::from_mins(1), client.next())
            .await
            .expect("timed out waiting for a world frame");
        match next? {
            Ok(ClientMessage::Text(text)) => Some(serde_json::from_str(&text).unwrap()),
            Ok(ClientMessage::Close(_)) | Err(_) => None,
            Ok(other) => panic!("unexpected frame: {other:?}"),
        }
    }

    /// Read one presentation frame and assert its data is a `pf.Screen`
    /// frame whose rows show the counter at `count`. Since the pf.Screen
    /// migration the roc-counter view returns screen JSON, not the bare
    /// `count=N` text these tests originally asserted.
    async fn assert_screen_data(client: &mut Client, count: u8) {
        let frame = next_frame(client).await.unwrap();
        let screen: serde_json::Value =
            serde_json::from_str(frame["data"].as_str().unwrap()).unwrap();
        assert_eq!(screen["kind"], "screen", "{frame}");
        assert!(
            screen["rows"].as_array().unwrap().iter().any(|row| {
                row.as_str()
                    .unwrap_or_default()
                    .contains(&format!("count={count}"))
            }),
            "no screen row shows count={count}: {screen}"
        );
    }

    /// Read one presentation frame from a legacy-text world: the view is plain
    /// UTF-8 (`count=N`), so the host sends it as-is in `data` and
    /// `parse_surface` yields no surface at all. Assert on that real shape.
    async fn assert_text_data(client: &mut Client, count: u8) {
        let frame = next_frame(client).await.unwrap();
        assert_eq!(frame["type"], "view", "{frame}");
        let data = frame["data"].as_str().unwrap();
        assert_eq!(data, format!("count={count}"), "{frame}");
        // `surface` is skipped when absent: no screen document is attached.
        assert!(frame.get("surface").is_none(), "{frame}");
        assert!(
            id_core::world_presentation::parse_surface(data)
                .unwrap()
                .is_none(),
            "legacy text must not parse as a screen document: {frame}"
        );
    }

    fn join(capability: &JoinCapability, after: Option<u64>) -> serde_json::Value {
        serde_json::json!({
            "type": "join",
            "capability": capability.expose(),
            "after": after,
        })
    }

    use id_worlds::world_session::encode_hex;

    #[tokio::test]
    async fn http_invites_and_websocket_joins_route_by_world_name() {
        let opener = id_worlds::world_hub::testing::MemoryOpener::new(false);
        let dyn_opener: std::sync::Arc<dyn id_worlds::world_hub::WorldOpener> = opener.clone();
        let hub = WorldHub::new(
            dyn_opener,
            Some("admin".to_owned()),
            "lobby",
            id_worlds::world_hub::HubLimits::default(),
        );
        let router = world_routes().with_state(WorldWebState {
            https_sessions: HeldHttpsSessions::default(),
            hub: Some(hub),
            cookie_secure: false,
        });

        let invite = |world: Option<&str>, auth: &str| {
            let body = match world {
                Some(world) => format!(r#"{{"display_name":"ann","world":"{world}"}}"#),
                None => r#"{"display_name":"ann"}"#.to_owned(),
            };
            Request::builder()
                .method("POST")
                .uri("/api/world/invite")
                .header("content-type", "application/json")
                .header("x-world-admin-token", auth)
                .body(Body::from(body))
                .unwrap()
        };
        // Outsiders cannot conjure worlds by naming them.
        let response = router
            .clone()
            .oneshot(invite(Some("arena"), "wrong"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        // An admin can: the world is created on first invite.
        let response = router
            .clone()
            .oneshot(invite(Some("arena"), "admin"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let capability = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        let addr = serve(router).await;

        let mut client = connect(
            addr,
            serde_json::json!({"type":"join","capability": capability,"world":"arena"}),
        )
        .await;
        let snapshot = next_frame(&mut client).await.unwrap();
        assert_eq!(snapshot["snapshot"]["world_id"], "arena");
        // The same capability, without naming the world, finds no such world.
        let mut stray = connect(
            addr,
            serde_json::json!({"type":"join","capability": capability}),
        )
        .await;
        assert_eq!(
            next_frame(&mut stray).await.unwrap()["message"],
            "unknown world"
        );
    }

    /// Oracle (#5728 acceptance, websocket entry point): on a
    /// bridge whose hub is pinned to one world, a join naming
    /// another world is refused with the session's `unknown world`
    /// error — the same refusal an unhosted world gets — while a
    /// join naming the pinned world reaches it and snapshots.
    #[tokio::test]
    async fn pinned_bridge_refuses_websocket_joins_to_other_worlds() {
        let opener = id_worlds::world_hub::testing::MemoryOpener::new(false);
        let dyn_opener: std::sync::Arc<dyn id_worlds::world_hub::WorldOpener> = opener.clone();
        let hub = WorldHub::new(
            dyn_opener,
            Some("admin".to_owned()),
            "lobby",
            id_worlds::world_hub::HubLimits::default(),
        );
        hub.create("arena").await.unwrap();
        hub.create("vault").await.unwrap();
        let router = world_routes().with_state(WorldWebState {
            https_sessions: HeldHttpsSessions::default(),
            hub: Some(hub.pinned_to("arena")),
            cookie_secure: false,
        });

        // Mint an invite on the pinned world through the bridge.
        let response = router
            .clone()
            .oneshot(invite_body(
                Some("admin"),
                r#"{"display_name":"ann","world":"arena"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let capability = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();

        let addr = serve(router).await;
        // A join naming the other world never reaches it.
        let mut stray = connect(
            addr,
            serde_json::json!({"type":"join","capability": capability, "world":"vault"}),
        )
        .await;
        assert_eq!(
            next_frame(&mut stray).await.unwrap()["message"],
            "unknown world"
        );
        // A join naming the pinned world snapshots it.
        let mut client = connect(
            addr,
            serde_json::json!({"type":"join","capability": capability, "world":"arena"}),
        )
        .await;
        let snapshot = next_frame(&mut client).await.unwrap();
        assert_eq!(snapshot["snapshot"]["world_id"], "arena");
    }

    #[tokio::test]
    async fn websocket_join_broadcast_and_catch_up() {
        let world = lobby();
        let addr = serve(app(Some(world.clone()), Some("admin"))).await;
        let (_, alice) = world
            .issue("alice".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let (_, bob) = world
            .issue("bob".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();

        let mut a = connect(addr, join(&alice, None)).await;
        assert_eq!(next_frame(&mut a).await.unwrap()["type"], "snapshot");
        let mut b = connect(addr, join(&bob, None)).await;
        assert_eq!(next_frame(&mut b).await.unwrap()["type"], "snapshot");

        a.send(ClientMessage::Text(
            r#"{"type":"chat","text":"hello"}"#.to_owned().into(),
        ))
        .await
        .unwrap();
        for client in [&mut a, &mut b] {
            let frame = next_frame(client).await.unwrap();
            assert_eq!(frame["type"], "event");
            assert!(frame.to_string().contains("hello"));
        }

        // Reconnect from before the chat: only the missed events replay, no snapshot.
        let mut late = connect(addr, join(&bob, Some(0))).await;
        let replay = next_frame(&mut late).await.unwrap();
        assert_eq!(replay["type"], "event");
        assert!(replay.to_string().contains("hello"));
    }

    #[tokio::test]
    async fn websocket_rejects_bad_first_frames_and_unknown_capabilities() {
        let world = lobby();
        let addr = serve(app(Some(world), Some("admin"))).await;

        let mut bad = connect(addr, serde_json::json!({"type": "chat", "text": "x"})).await;
        assert_eq!(next_frame(&mut bad).await.unwrap()["type"], "error");
        assert!(next_frame(&mut bad).await.is_none());

        let forged = JoinCapability::from_wire("0".repeat(64));
        let mut denied = connect(addr, join(&forged, None)).await;
        assert_eq!(
            next_frame(&mut denied).await.unwrap()["message"],
            "join denied"
        );
        assert!(next_frame(&mut denied).await.is_none());

        let oversized = JoinCapability::from_wire("f".repeat(300));
        let mut long = connect(addr, join(&oversized, None)).await;
        assert_eq!(next_frame(&mut long).await.unwrap()["type"], "error");
    }

    #[tokio::test]
    async fn browser_websocket_can_upload_and_run_a_roc_module() {
        use iroh_blobs::store::mem::MemStore;

        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let blobs: iroh_blobs::api::Store = MemStore::new().into();
        let service = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(blobs.clone());
        let addr = serve(world_routes().with_state(WorldWebState {
            https_sessions: HeldHttpsSessions::default(),
            hub: Some(WorldHub::single(service)),
            cookie_secure: false,
        }))
        .await;
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm");
        let (mut uploader, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world"))
            .await
            .unwrap();
        uploader
            .send(ClientMessage::Text(
                serde_json::json!({
                    "type": "install_begin",
                    "admin_token": "admin",
                    "total_bytes": wasm.len(),
                    "module_hash": null,
                    "seed": 99,
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();
        let ready = next_frame(&mut uploader).await.unwrap();
        assert_eq!(ready["type"], "upload_ready");
        let chunk_bytes = ready["chunk_bytes"].as_u64().unwrap() as usize;
        for (index, chunk) in wasm.chunks(chunk_bytes).enumerate() {
            uploader
                .send(ClientMessage::Text(
                    serde_json::json!({
                        "type": "install_chunk",
                        "offset": index * chunk_bytes,
                        "data_hex": encode_hex(chunk),
                    })
                    .to_string()
                    .into(),
                ))
                .await
                .unwrap();
        }
        uploader
            .send(ClientMessage::Text(
                serde_json::json!({"type": "install_end"})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let installed = next_frame(&mut uploader).await.unwrap();
        assert_eq!(installed["type"], "module_installed");
        let hash: iroh_blobs::Hash = installed["module_hash"].as_str().unwrap().parse().unwrap();
        assert!(blobs.blobs().has(hash).await.unwrap());

        let (_, capability) = world
            .issue("browser".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let mut player = connect(addr, join(&capability, None)).await;
        assert_eq!(next_frame(&mut player).await.unwrap()["type"], "snapshot");
        assert_screen_data(&mut player, 0).await;
        player
            .send(ClientMessage::Text(
                r#"{"type":"input","data_hex":"696e63"}"#.into(),
            ))
            .await
            .unwrap();
        assert_eq!(next_frame(&mut player).await.unwrap()["type"], "event");
        assert_screen_data(&mut player, 1).await;
    }

    #[tokio::test]
    async fn browser_websocket_can_compile_install_and_run_roc_sources() {
        use iroh_blobs::store::mem::MemStore;
        use std::path::PathBuf;

        let roc_bin = std::env::var("ID_ROC_BIN").ok().or_else(|| {
            std::process::Command::new("roc")
                .arg("version")
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|_| "roc".to_owned())
        });
        let Some(roc_bin) = roc_bin else {
            eprintln!("skipping: no Roc compiler available (set ID_ROC_BIN or install roc)");
            return;
        };
        let platform_dir = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-world"
        ));
        if !platform_dir.join("targets/wasm32/host.wasm").is_file() {
            eprintln!(
                "skipping: Roc world platform assets unavailable (run examples/roc-world/build-host.sh)"
            );
            return;
        }
        let compiler = id_worlds::world_compile::Compiler::new(platform_dir, roc_bin).unwrap();
        let source = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-counter/main.roc"
        ))
        .unwrap();
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        // roc-counter's main.roc imports pf.Screen and pf.RocText, and the
        // compile gate admits only capabilities the world has granted;
        // grant them the way an admin would (`id world caps --grant`).
        world
            .update_caps(vec!["Screen".to_owned(), "RocText".to_owned()], Vec::new())
            .await
            .unwrap();
        let blobs: iroh_blobs::api::Store = MemStore::new().into();
        let service = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(blobs.clone())
            .with_compiler(compiler)
            .with_source_only(true);
        let addr = serve(world_routes().with_state(WorldWebState {
            https_sessions: HeldHttpsSessions::default(),
            hub: Some(WorldHub::single(service)),
            cookie_secure: false,
        }))
        .await;
        let (mut uploader, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world"))
            .await
            .unwrap();
        uploader
            .send(ClientMessage::Text(
                serde_json::json!({
                    "type": "compile",
                    "admin_token": "admin",
                    "files": [{ "name": "main.roc", "content": source }],
                    "seed": 99,
                    "native": false,
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();
        let compiled = next_frame(&mut uploader).await.unwrap();
        assert_eq!(compiled["type"], "compiled", "{compiled}");
        let hash: iroh_blobs::Hash = compiled["module_hash"].as_str().unwrap().parse().unwrap();
        assert!(blobs.blobs().has(hash).await.unwrap());

        let (_, capability) = world
            .issue("browser".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let mut player = connect(addr, join(&capability, None)).await;
        assert_eq!(next_frame(&mut player).await.unwrap()["type"], "snapshot");
        assert_screen_data(&mut player, 0).await;
        player
            .send(ClientMessage::Text(
                r#"{"type":"input","data_hex":"696e63"}"#.into(),
            ))
            .await
            .unwrap();
        assert_eq!(next_frame(&mut player).await.unwrap()["type"], "event");
        assert_screen_data(&mut player, 1).await;
    }

    #[tokio::test]
    async fn browser_websocket_can_upload_and_run_a_text_only_roc_module() {
        use iroh_blobs::store::mem::MemStore;

        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let blobs: iroh_blobs::api::Store = MemStore::new().into();
        let service = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(blobs.clone());
        let addr = serve(world_routes().with_state(WorldWebState {
            https_sessions: HeldHttpsSessions::default(),
            hub: Some(WorldHub::single(service)),
            cookie_secure: false,
        }))
        .await;
        let wasm = include_bytes!("../../../examples/roc-text-counter/text-counter.wasm");
        let (mut uploader, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world"))
            .await
            .unwrap();
        uploader
            .send(ClientMessage::Text(
                serde_json::json!({
                    "type": "install_begin",
                    "admin_token": "admin",
                    "total_bytes": wasm.len(),
                    "module_hash": null,
                    "seed": 99,
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();
        let ready = next_frame(&mut uploader).await.unwrap();
        assert_eq!(ready["type"], "upload_ready");
        let chunk_bytes = ready["chunk_bytes"].as_u64().unwrap() as usize;
        for (index, chunk) in wasm.chunks(chunk_bytes).enumerate() {
            uploader
                .send(ClientMessage::Text(
                    serde_json::json!({
                        "type": "install_chunk",
                        "offset": index * chunk_bytes,
                        "data_hex": encode_hex(chunk),
                    })
                    .to_string()
                    .into(),
                ))
                .await
                .unwrap();
        }
        uploader
            .send(ClientMessage::Text(
                serde_json::json!({"type": "install_end"})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        let installed = next_frame(&mut uploader).await.unwrap();
        assert_eq!(installed["type"], "module_installed");
        let hash: iroh_blobs::Hash = installed["module_hash"].as_str().unwrap().parse().unwrap();
        assert!(blobs.blobs().has(hash).await.unwrap());

        let (_, capability) = world
            .issue("browser".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let mut player = connect(addr, join(&capability, None)).await;
        assert_eq!(next_frame(&mut player).await.unwrap()["type"], "snapshot");
        assert_text_data(&mut player, 0).await;
        player
            .send(ClientMessage::Text(
                r#"{"type":"input","data_hex":"696e63"}"#.into(),
            ))
            .await
            .unwrap();
        assert_eq!(next_frame(&mut player).await.unwrap()["type"], "event");
        assert_text_data(&mut player, 1).await;
    }

    #[tokio::test]
    async fn browser_websocket_can_compile_install_and_run_text_only_roc_sources() {
        use iroh_blobs::store::mem::MemStore;
        use std::path::PathBuf;

        let roc_bin = std::env::var("ID_ROC_BIN").ok().or_else(|| {
            std::process::Command::new("roc")
                .arg("version")
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|_| "roc".to_owned())
        });
        let Some(roc_bin) = roc_bin else {
            eprintln!("skipping: no Roc compiler available (set ID_ROC_BIN or install roc)");
            return;
        };
        let platform_dir = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-world"
        ));
        if !platform_dir.join("targets/wasm32/host.wasm").is_file() {
            eprintln!(
                "skipping: Roc world platform assets unavailable (run examples/roc-world/build-host.sh)"
            );
            return;
        }
        let compiler = id_worlds::world_compile::Compiler::new(platform_dir, roc_bin).unwrap();
        let source = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-text-counter/main.roc"
        ))
        .unwrap();
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        // roc-text-counter's main.roc imports no platform modules, so it needs
        // no grant. Admit everything the default ceiling admits except
        // `Screen`: a text-only world must compile without it.
        let ceiling: Vec<String> = id_worlds::world_caps::default_ceiling_names()
            .into_iter()
            .filter(|name| name != "Screen")
            .collect();
        world.set_caps_ceiling(ceiling).await.unwrap();
        let blobs: iroh_blobs::api::Store = MemStore::new().into();
        let service = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(blobs.clone())
            .with_compiler(compiler)
            .with_source_only(true);
        let addr = serve(world_routes().with_state(WorldWebState {
            https_sessions: HeldHttpsSessions::default(),
            hub: Some(WorldHub::single(service)),
            cookie_secure: false,
        }))
        .await;
        let (mut uploader, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world"))
            .await
            .unwrap();
        uploader
            .send(ClientMessage::Text(
                serde_json::json!({
                    "type": "compile",
                    "admin_token": "admin",
                    "files": [{ "name": "main.roc", "content": source }],
                    "seed": 99,
                    "native": false,
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();
        let compiled = next_frame(&mut uploader).await.unwrap();
        assert_eq!(compiled["type"], "compiled", "{compiled}");
        let hash: iroh_blobs::Hash = compiled["module_hash"].as_str().unwrap().parse().unwrap();
        assert!(blobs.blobs().has(hash).await.unwrap());

        let (_, capability) = world
            .issue("browser".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let mut player = connect(addr, join(&capability, None)).await;
        assert_eq!(next_frame(&mut player).await.unwrap()["type"], "snapshot");
        assert_text_data(&mut player, 0).await;
        player
            .send(ClientMessage::Text(
                r#"{"type":"input","data_hex":"696e63"}"#.into(),
            ))
            .await
            .unwrap();
        assert_eq!(next_frame(&mut player).await.unwrap()["type"], "event");
        assert_text_data(&mut player, 1).await;
    }

    #[tokio::test]
    async fn browser_websocket_rejects_roc_compile_without_admin_auth() {
        let addr = serve(app(Some(lobby()), Some("admin"))).await;
        let (mut client, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world"))
            .await
            .unwrap();
        client
            .send(ClientMessage::Text(
                serde_json::json!({
                    "type": "compile",
                    "admin_token": "wrong",
                    "files": [{ "name": "main.roc", "content": "app [main!] { pf: platform \"x\" }" }],
                    "seed": 1,
                    "native": false,
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();
        let denied = next_frame(&mut client).await.unwrap();
        assert_eq!(denied["type"], "error");
        assert_eq!(denied["message"], "compile denied");
    }

    #[tokio::test]
    async fn revoked_idle_participant_is_disconnected_immediately() {
        let world = lobby();
        let addr = serve(app(Some(world.clone()), Some("admin"))).await;
        let (alice_id, alice) = world
            .issue("alice".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let (_, bob) = world
            .issue("bob".to_owned(), id_worlds::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let mut a = connect(addr, join(&alice, None)).await;
        assert_eq!(next_frame(&mut a).await.unwrap()["type"], "snapshot");

        assert!(world.revoke(alice_id.id).await.unwrap());
        let closed = next_frame(&mut a).await.unwrap();
        assert_eq!(closed["type"], "error");
        assert_eq!(closed["message"], "world capability revoked");
        assert!(next_frame(&mut a).await.is_none());
        // An idle peer remains connected and can publish after its neighbor is
        // revoked, which demonstrates revocation didn't poison the world.
        assert_eq!(world.chat(bob, "still here").await.unwrap().sequence, 1);
    }

    #[tokio::test]
    async fn two_apps_bind_distinct_sockets() {
        // App A keeps the historical binding; app B binds its own
        // socket from its [interfaces.web] section (#2325).
        let addr_a = serve(world_routes().with_state(WorldWebState {
            https_sessions: HeldHttpsSessions::default(),
            hub: Some(WorldHub::single(WorldService::new(lobby(), None))),
            cookie_secure: false,
        }))
        .await;
        let addr_b = serve(world_routes_at("/ws/arena").with_state(WorldWebState {
            https_sessions: HeldHttpsSessions::default(),
            hub: Some(WorldHub::single(WorldService::new(lobby(), None))),
            cookie_secure: false,
        }))
        .await;

        // Each app answers a websocket handshake on its own socket...
        let (mut client_a, _) = tokio_tungstenite::connect_async(format!("ws://{addr_a}/ws/world"))
            .await
            .unwrap();
        let (mut client_b, _) = tokio_tungstenite::connect_async(format!("ws://{addr_b}/ws/arena"))
            .await
            .unwrap();
        // ...and neither answers on the other's: the bindings are
        // distinct, not aliased.
        assert!(
            tokio_tungstenite::connect_async(format!("ws://{addr_a}/ws/arena"))
                .await
                .is_err()
        );
        assert!(
            tokio_tungstenite::connect_async(format!("ws://{addr_b}/ws/world"))
                .await
                .is_err()
        );
        let _ = client_a.close(None).await;
        let _ = client_b.close(None).await;
    }

    #[tokio::test]
    async fn http_routes_serve_without_a_socket() {
        // The shared HTTP surface is served even when an app binds
        // no live channel (Codex P2 on #3894): metrics answers 401
        // (route present, no token) rather than 404 (route absent),
        // and the script-free explore page renders.
        let router = world_http_routes().with_state(WorldWebState {
            https_sessions: HeldHttpsSessions::default(),
            hub: Some(WorldHub::single(WorldService::new(lobby(), None))),
            cookie_secure: false,
        });
        let metrics = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/world/metrics")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(metrics.status(), StatusCode::UNAUTHORIZED);
        let explore = router
            .oneshot(
                Request::builder()
                    .uri("/explore")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(explore.status(), StatusCode::OK);
    }
}
