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
    FutureExt, SinkExt, StreamExt,
    future::BoxFuture,
    stream::{SplitSink, SplitStream},
};
use id_caps::cap_baseline::BaselineStore;
use id_caps::cap_notice::{GrantPageWorld, grant_page_listing};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    future::Future,
    sync::{Arc, Mutex},
};

use id_directory::directory::Refusal;
use id_directory::directory_auth::{Caller, RetryAfterMs, Signed};
use id_directory::directory_view::DirectoryAction;
use id_worlds::world::JoinCapability;
use id_worlds::world_caller_context::{VerifiedWorldCaller, WorldCallerContextVerifier};
use id_worlds::world_hub::{ResolveError, WorldHub};
use id_worlds::world_session::{Inbound, InviteError, MAX_FRAME_BYTES, SessionIo, run_session};

use super::world_ws_profile::{
    PostcardInboundOutcome, PostcardProfileState, decode_legacy_direct_frame,
};
use super::wss_https::{
    MAX_WS_MESSAGE_BYTES, POSTCARD_SUBPROTOCOL, WSS_SUBPROTOCOL, decode_carrier_message,
};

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
    /// (#18618): a session keyed by its `/id/session/{id}` ID outlives
    /// any single HTTP request, so presence and join state survive
    /// between a client's POST batches and its SSE stream.
    pub https_sessions: HeldHttpsSessions,
}

type WorldWsAdapter = Arc<dyn Fn(WorldWebState, WebSocket) -> BoxFuture<'static, ()> + Send + Sync>;

/// Registry for WebSocket subprotocol adapters mounted at a world socket.
///
/// `id.v1` is installed by default. Additional protocols must be registered
/// explicitly; a requested but unregistered protocol is rejected before the
/// socket upgrades, so a client cannot accidentally speak one protocol to
/// another protocol's handler.
#[derive(Clone)]
pub struct WorldWsAdapterRegistry {
    adapters: BTreeMap<String, WorldWsAdapter>,
}

impl std::fmt::Debug for WorldWsAdapterRegistry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WorldWsAdapterRegistry")
            .field("protocols", &self.adapters.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl Default for WorldWsAdapterRegistry {
    fn default() -> Self {
        let mut registry = Self {
            adapters: BTreeMap::new(),
        };
        registry.adapters.insert(
            WSS_SUBPROTOCOL.to_owned(),
            Arc::new(|state, socket| {
                async move {
                    if let Some(hub) = state.hub {
                        run_ws_session_with_caller(
                            &hub,
                            socket,
                            WS_PING_INTERVAL,
                            state.https_sessions.current_caller.clone(),
                        )
                        .await;
                    }
                }
                .boxed()
            }),
        );
        registry.adapters.insert(
            POSTCARD_SUBPROTOCOL.to_owned(),
            Arc::new(|state, socket| {
                async move {
                    if let Some(hub) = state.hub {
                        run_ws_session_with_format_and_caller(
                            &hub,
                            socket,
                            WS_PING_INTERVAL,
                            WsInboundFormat::PostcardV1,
                            state.https_sessions.current_caller.clone(),
                        )
                        .await;
                    }
                }
                .boxed()
            }),
        );
        registry
    }
}

impl WorldWsAdapterRegistry {
    /// Register an adapter for one RFC 6455 subprotocol token.
    ///
    /// The callback receives the route state and upgraded socket. Duplicate
    /// tokens and invalid HTTP header values are rejected.
    pub fn register<F, Fut>(
        &mut self,
        protocol: impl Into<String>,
        adapter: F,
    ) -> Result<(), String>
    where
        F: Fn(WorldWebState, WebSocket) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let protocol = protocol.into();
        if protocol.is_empty() || !protocol.bytes().all(is_websocket_protocol_token_byte) {
            return Err("invalid WebSocket subprotocol token".to_owned());
        }
        if self.adapters.contains_key(&protocol) {
            return Err(format!(
                "WebSocket subprotocol already registered: {protocol}"
            ));
        }
        self.adapters.insert(
            protocol,
            Arc::new(move |state, socket| adapter(state, socket).boxed()),
        );
        Ok(())
    }

    fn protocols(&self) -> impl Iterator<Item = String> {
        self.adapters.keys().cloned()
    }

    fn adapter(&self, protocol: &str) -> Option<WorldWsAdapter> {
        self.adapters.get(protocol).cloned()
    }
}

fn is_websocket_protocol_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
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
    world_routes_at_with_adapters(socket, WorldWsAdapterRegistry::default())
}

/// Routes the world HTTP surface and dispatches the selected WebSocket
/// subprotocol through `adapters`. The default `world_routes_at` registry
/// contains only `id.v1`; callers can add independently implemented
/// protocols without changing the existing JSON world session.
pub fn world_routes_at_with_adapters(
    socket: &str,
    adapters: WorldWsAdapterRegistry,
) -> axum::Router<WorldWebState> {
    world_http_routes().route(
        socket,
        axum::routing::get(
            move |State(state): State<WorldWebState>, headers: HeaderMap, ws: WebSocketUpgrade| {
                handler_with_adapters(state, headers, ws, adapters.clone())
            },
        ),
    )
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
        .route(
            "/api/world/grant-page",
            axum::routing::post(grant_page_handler),
        )
        .route("/api/world/invite", axum::routing::post(invite_handler))
        .route(
            "/api/world/current-release",
            axum::routing::get(current_release_handler),
        )
        .route(
            "/api/world/current-release/module",
            axum::routing::get(current_release_module_handler),
        )
        .route(
            "/api/world/host-view",
            axum::routing::get(host_view_handler),
        )
        .route("/api/world/metrics", axum::routing::get(metrics_handler))
        .merge(super::explore::explore_routes())
        .merge(super::world_locks::lock_routes())
        .route(
            "/api/world/directory",
            axum::routing::get(directory_read_handler).post(directory_write_handler),
        )
        .route(
            "/id/session/{id}",
            axum::routing::post(https_session_post_handler).delete(https_session_delete_handler),
        )
        .route(
            "/id/session/{id}/stream",
            axum::routing::get(https_session_sse_handler),
        )
}

#[derive(Debug, Deserialize)]
struct GrantPageRequest {
    /// The caller owns this client-side state; the server only maps it to the
    /// fixed-text listing model and never stores or changes the baseline.
    baseline_store: BaselineStore,
}

#[derive(Debug, Serialize)]
struct GrantPageResponse {
    worlds: Vec<GrantPageWorld>,
}

async fn grant_page_handler(Json(request): Json<GrantPageRequest>) -> Response {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(GrantPageResponse {
            worlds: grant_page_listing(&request.baseline_store),
        }),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
struct HostViewQuery {
    world: Option<String>,
    after: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CurrentReleaseQuery {
    world: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CurrentReleaseModuleQuery {
    world: Option<String>,
    module_hash: String,
}

#[derive(Debug, Serialize)]
struct CurrentReleaseProofResponse {
    active_module_hash: Option<String>,
    active_module_provenance: Option<id_worlds::world::ModuleProvenance>,
}

/// Read the active release proof without admitting a participant. The guest
/// token is checked by the world actor, and the returned publisher signature
/// is independently verified by the browser before it opens a join socket.
async fn current_release_handler(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    Query(query): Query<CurrentReleaseQuery>,
) -> Response {
    let Some(hub) = state.hub else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(token) = bearer_token(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let lease = match hub.lease(query.world.as_deref(), None).await {
        Ok(lease) => lease,
        Err(error) => return lease_failure_response(&error),
    };
    let service = lease.service();
    if service
        .world()
        .participant_id(JoinCapability::from_wire(token.to_owned()))
        .await
        .is_err()
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(CurrentReleaseProofResponse {
            active_module_hash: service.active_module_hash().await,
            active_module_provenance: service.active_module_provenance().await,
        }),
    )
        .into_response()
}

/// Download only the active module whose hash the browser just verified.
/// Rechecking the hash here makes a module change between proof and payload
/// fetch a refusal; the serialized join command checks it once more at
/// participant admission.
async fn current_release_module_handler(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
    Query(query): Query<CurrentReleaseModuleQuery>,
) -> Response {
    let Some(hub) = state.hub else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(token) = bearer_token(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let lease = match hub.lease(query.world.as_deref(), None).await {
        Ok(lease) => lease,
        Err(error) => return lease_failure_response(&error),
    };
    let service = lease.service();
    if service
        .world()
        .participant_id(JoinCapability::from_wire(token.to_owned()))
        .await
        .is_err()
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if service.active_module_hash().await.as_deref() != Some(query.module_hash.as_str()) {
        return StatusCode::CONFLICT.into_response();
    }
    let bytes = match service.module_bytes(&query.module_hash).await {
        Ok(bytes) if id_worlds::world_session::module_hash(&bytes) == query.module_hash => bytes,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_TYPE, "application/wasm"),
        ],
        Bytes::from(bytes),
    )
        .into_response()
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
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

/// The world admin secret, accepted the same way on every admin
/// route (#18622): the dedicated `x-world-admin-token` header, or
/// `Authorization: Bearer <secret>` — the dedicated header is the
/// original spelling and stays as the alias. Before #18622 the
/// routes disagreed (invite and host-view read only the header,
/// metrics only the Bearer form), so a caller holding the secret
/// could be refused by one route and accepted by another.
pub(super) fn admin_secret(headers: &HeaderMap) -> Option<&str> {
    if let Some(token) = headers
        .get("x-world-admin-token")
        .and_then(|value| value.to_str().ok())
    {
        return Some(token);
    }
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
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
    let Some(token) = admin_secret(&headers) else {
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

/// A histogram bound in microseconds as a Prometheus `le` value in seconds.
/// Decimal digits are written exactly, so sub-millisecond bounds keep
/// distinct labels (#29514).
fn prometheus_seconds_bound(bound_us: u64) -> String {
    let whole = bound_us / 1_000_000;
    let fraction = bound_us % 1_000_000;
    if fraction == 0 {
        return whole.to_string();
    }
    let digits = format!("{fraction:06}");
    format!("{whole}.{}", digits.trim_end_matches('0'))
}

async fn metrics_handler(
    State(state): State<WorldWebState>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    let hub = state.hub.ok_or(StatusCode::NOT_FOUND)?;

    let token = admin_secret(&headers).ok_or(StatusCode::UNAUTHORIZED)?;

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
                    out.push_str(&format!(
                        "{}_bucket{{le=\"{}\"}} {}\n",
                        name,
                        prometheus_seconds_bound(hist.bucket_bounds_us[i]),
                        cumulative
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
    if let Some(Refusal::RateLimited(message)) = error.downcast_ref::<Refusal>() {
        let body = match error.downcast_ref::<RetryAfterMs>() {
            Some(RetryAfterMs { remaining }) => {
                let retry_after = remaining.div_ceil(1_000).to_string();
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    [(header::RETRY_AFTER, retry_after)],
                    Json(serde_json::json!({
                        "error": message,
                        "reason": "rate_limited",
                        "retry_after_ms": remaining,
                    })),
                )
                    .into_response();
            }
            None => serde_json::json!({
                "error": message,
                "reason": "rate_limited",
            }),
        };
        return (StatusCode::TOO_MANY_REQUESTS, Json(body)).into_response();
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
    let supplied = admin_secret(&headers);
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

async fn handler_with_adapters(
    mut state: WorldWebState,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    adapters: WorldWsAdapterRegistry,
) -> Response {
    let caller = state.https_sessions.verify_caller(&headers);
    state.https_sessions = state.https_sessions.scoped_to_caller(caller);
    if state.hub.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    // §3.2 correction (#5811 → #8215): one binary message carries the whole
    // length-prefixed frame (4-byte prefix + payload), so the ceiling is
    // MAX_FRAME_BYTES + 4. The payload limit itself is unchanged.
    // Subprotocols select a carrier adapter; the schema version stays inside
    // the first ID frames (#5809), never in the HTTP negotiation token.
    let requested_protocols = ws.requested_protocols().count();
    let ws = ws.protocols(adapters.protocols());
    let adapter = match ws.selected_protocol() {
        Some(protocol) => protocol
            .to_str()
            .ok()
            .and_then(|protocol| adapters.adapter(protocol)),
        None if requested_protocols == 0 => adapters.adapter(WSS_SUBPROTOCOL),
        None => None,
    };
    let Some(adapter) = adapter else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    ws.max_message_size(MAX_WS_MESSAGE_BYTES)
        .on_upgrade(move |socket| async move {
            adapter(state, socket).await;
        })
}

/// How often the server pings an open world socket (#18620). Thirty
/// seconds sits well under common proxy and intermediary idle limits
/// (~60–100 s), so a live peer's socket is never reaped for silence
/// by the path — only by the session's own rules.
const WS_PING_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);

async fn run_ws_session(hub: &WorldHub, socket: WebSocket, ping_interval: std::time::Duration) {
    run_ws_session_with_caller(hub, socket, ping_interval, None).await;
}

async fn run_ws_session_with_caller(
    hub: &WorldHub,
    socket: WebSocket,
    ping_interval: std::time::Duration,
    caller: Option<VerifiedWorldCaller>,
) {
    run_ws_session_with_format_and_caller(
        hub,
        socket,
        ping_interval,
        WsInboundFormat::LengthPrefixedJson,
        caller,
    )
    .await;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WsInboundFormat {
    /// The existing `id.v1` carrier accepts JSON text and length-prefixed
    /// binary messages containing JSON payloads.
    LengthPrefixedJson,
    /// The versioned postcard subprotocol accepts one #5808 direct frame
    /// per binary message, with a JSON world-session request as payload.
    PostcardV1,
}

/// One logical stream is carried by each `id.postcard.v1` WebSocket.
#[cfg(test)]
use super::world_ws_profile::POSTCARD_STREAM_ID;

async fn run_ws_session_with_format_and_caller(
    hub: &WorldHub,
    socket: WebSocket,
    ping_interval: std::time::Duration,
    inbound_format: WsInboundFormat,
    caller: Option<VerifiedWorldCaller>,
) {
    // The HTTP server has no configured durable Iroh endpoint identity.
    // Give this postcard connection an ephemeral Ed25519 endpoint ID for
    // envelope attribution; WSS authenticates the server, and this ID is
    // not a signature or a durable identity claim.
    let postcard_profile = if inbound_format == WsInboundFormat::PostcardV1 {
        let server_sender = ed25519_dalek::SigningKey::generate(&mut rand::rng())
            .verifying_key()
            .to_bytes();
        match PostcardProfileState::new(server_sender) {
            Ok(state) => Some(state),
            Err(_) => return,
        }
    } else {
        None
    };
    let (sender, receiver) = socket.split();
    let mut io = WsIo {
        sender,
        receiver,
        pending: std::collections::VecDeque::new(),
        inbound_format,
        postcard_profile,
        caller,
        next_postcard_sequence: 0,
        ping: tokio::time::interval_at(tokio::time::Instant::now() + ping_interval, ping_interval),
        awaiting_pong: false,
    };
    run_session(hub, &mut io).await;
    // Flush an RFC6455 close frame after the final application response. In
    // particular, admission errors must reach clients that are polling the
    // peer when the session ends; dropping the split sink can otherwise turn
    // a queued error into an abrupt TCP close. A stalled peer is bounded.
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        io.sender.send(Message::Close(None)),
    )
    .await;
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

/// Decode one unnegotiated #5808 legacy-v1 postcard frame for the world
/// endpoint, strictly capped to `WireProfile::Standard` with `flags == 0` and
/// no extension TLVs.
#[cfg(test)]
fn postcard_payload_to_inbound(payload: &[u8]) -> (Inbound, Option<[u8; 32]>) {
    decode_legacy_direct_frame(payload)
}

/// Server frames retained per held session for SSE replay. A stream
/// that resumes with a `Last-Event-ID` older than the retained window
/// receives the retained tail, never a renumbered sequence.
const MAX_HELD_SESSION_FRAMES: usize = 4096;

/// Inbound queue depth for a held session. Frames beyond this are
/// refused by the POST handler (the client retries), never dropped
/// silently mid-session.
const HELD_SESSION_INBOUND_CAPACITY: usize = 256;

/// One world session held server-side for the HTTPS fallback carrier
/// (#18618). The session driver runs in its own task over
/// [`HeldSessionIo`]; POST batches feed its inbound queue and every
/// outbound frame is appended to a sequenced log that the SSE stream
/// replays and follows. Sending never blocks on a reader — the log is
/// the buffer — so a batch that produces more replies than the old
/// capacity-64 drain channel held cannot stall the session.
struct HeldSession {
    inbound: Mutex<Option<tokio::sync::mpsc::Sender<Inbound>>>,
    caller: Option<VerifiedWorldCaller>,
    log: Mutex<HeldFrameLog>,
    notify: tokio::sync::Notify,
}

#[derive(Default)]
struct HeldFrameLog {
    frames: std::collections::VecDeque<(u64, String)>,
    next_seq: u64,
    ended: bool,
}

impl std::fmt::Debug for HeldSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeldSession").finish_non_exhaustive()
    }
}

impl HeldSession {
    fn new(
        inbound: tokio::sync::mpsc::Sender<Inbound>,
        caller: Option<VerifiedWorldCaller>,
    ) -> Self {
        Self {
            inbound: Mutex::new(Some(inbound)),
            caller,
            log: Mutex::new(HeldFrameLog {
                frames: std::collections::VecDeque::new(),
                next_seq: 1,
                ended: false,
            }),
            notify: tokio::sync::Notify::new(),
        }
    }

    fn record(&self, frame: String) {
        {
            let mut log = self
                .log
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let seq = log.next_seq;
            log.next_seq += 1;
            log.frames.push_back((seq, frame));
            while log.frames.len() > MAX_HELD_SESSION_FRAMES {
                log.frames.pop_front();
            }
        }
        self.notify.notify_waiters();
    }

    /// The oldest retained frame with a sequence greater than `after`,
    /// plus whether the session has ended.
    fn frame_after(&self, after: u64) -> (Option<(u64, String)>, bool) {
        let log = self
            .log
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (
            log.frames
                .iter()
                .find(|(seq, _)| *seq > after)
                .map(|(seq, frame)| (*seq, frame.clone())),
            log.ended,
        )
    }

    /// Returns the oldest retained sequence if `after > 0` falls before the
    /// retained ring window, signaling that an SSE client must resnapshot.
    fn gap_before(&self, after: u64) -> Option<u64> {
        if after == 0 {
            return None;
        }
        let log = self
            .log
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match log.frames.front() {
            Some((oldest, _)) if *oldest > after + 1 => Some(*oldest),
            None if log.next_seq > after + 1 => Some(log.next_seq),
            _ => None,
        }
    }

    /// Highest sequence assigned so far (0 before the first frame).
    fn head_seq(&self) -> u64 {
        let log = self
            .log
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        log.next_seq - 1
    }

    /// All retained frames with a sequence greater than `after`, in order.
    fn frames_after(&self, after: u64) -> Vec<String> {
        let log = self
            .log
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        log.frames
            .iter()
            .filter(|(seq, _)| *seq > after)
            .map(|(_, frame)| frame.clone())
            .collect()
    }

    fn is_ended(&self) -> bool {
        self.log
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .ended
    }

    fn mark_ended(&self) {
        {
            let mut log = self
                .log
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            log.ended = true;
        }
        self.notify.notify_waiters();
    }

    /// End the session from the client side (leave): dropping the
    /// inbound sender makes the driver's next `recv` return
    /// [`Inbound::Closed`], exactly like a closed WebSocket.
    fn leave(&self) {
        let mut inbound = self
            .inbound
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *inbound = None;
    }
}

/// The [`SessionIo`] half of a held session: inbound frames arrive over
/// the POST-fed channel, outbound frames go to the session's log.
struct HeldSessionIo {
    inbound: tokio::sync::mpsc::Receiver<Inbound>,
    session: Arc<HeldSession>,
}

impl SessionIo for HeldSessionIo {
    async fn recv(&mut self) -> Inbound {
        self.inbound.recv().await.unwrap_or(Inbound::Closed)
    }

    async fn send(&mut self, frame: String) -> bool {
        if self.session.is_ended() {
            return false;
        }
        self.session.record(frame);
        true
    }

    fn authenticated_caller_jurisdiction(&self) -> Option<&str> {
        self.session
            .caller
            .as_ref()
            .map(|caller| caller.jurisdiction.as_str())
    }
}

#[derive(Clone)]
struct CallerContextConfig {
    secret: Arc<[u8]>,
    issuer: Arc<str>,
    audience: Arc<str>,
}

impl CallerContextConfig {
    fn from_environment() -> Option<Self> {
        let secret = std::env::var("WORLD_CALLER_CONTEXT_SECRET")
            .ok()?
            .into_bytes();
        let issuer = std::env::var("WORLD_CALLER_CONTEXT_ISSUER").ok()?;
        let audience = std::env::var("WORLD_CALLER_CONTEXT_AUDIENCE").ok()?;
        if secret.len() < 32 || issuer.trim().is_empty() || audience.trim().is_empty() {
            return None;
        }
        Some(Self {
            secret: Arc::from(secret),
            issuer: Arc::from(issuer),
            audience: Arc::from(audience),
        })
    }
}

impl std::fmt::Debug for CallerContextConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallerContextConfig")
            .field("secret_bytes", &self.secret.len())
            .field("issuer", &self.issuer)
            .field("audience", &self.audience)
            .finish()
    }
}

/// Registry of held HTTPS sessions, keyed by the client-chosen session
/// ID in `/id/session/{id}`. One registry per served bridge state, so
/// two apps served side by side never share sessions. The same state owns
/// the hosted caller-context verifier used by both HTTP and WebSocket entry.
pub struct HeldHttpsSessions {
    inner: Arc<Mutex<std::collections::HashMap<String, Arc<HeldSession>>>>,
    caller_context_config: Option<Arc<CallerContextConfig>>,
    current_caller: Option<VerifiedWorldCaller>,
}

impl Clone for HeldHttpsSessions {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            caller_context_config: self.caller_context_config.clone(),
            current_caller: self.current_caller.clone(),
        }
    }
}

impl Default for HeldHttpsSessions {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(std::collections::HashMap::new())),
            caller_context_config: CallerContextConfig::from_environment().map(Arc::new),
            current_caller: None,
        }
    }
}

impl std::fmt::Debug for HeldHttpsSessions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeldHttpsSessions").finish_non_exhaustive()
    }
}

impl HeldHttpsSessions {
    fn verify_caller(&self, headers: &HeaderMap) -> Option<VerifiedWorldCaller> {
        let config = self.caller_context_config.as_ref()?;
        let token = headers.get("x-id-world-caller-context")?.to_str().ok()?;
        let verifier =
            WorldCallerContextVerifier::new(&config.secret, &config.issuer, &config.audience)
                .ok()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs();
        verifier.verify(token, now).ok()
    }

    fn scoped_to_caller(&self, caller: Option<VerifiedWorldCaller>) -> Self {
        let mut scoped = self.clone();
        scoped.current_caller = caller;
        scoped
    }

    fn get(&self, session_id: &str) -> Option<Arc<HeldSession>> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner.get(session_id).cloned()
    }

    /// The live session for `session_id`, spawning its driver task on
    /// first use. A session whose driver has ended is replaced, so a
    /// POST after the previous session ended starts a fresh session
    /// under the same ID (the client re-joins, as after any drop).
    fn get_or_spawn(
        &self,
        session_id: &str,
        hub: &WorldHub,
        caller: Option<VerifiedWorldCaller>,
    ) -> Option<Arc<HeldSession>> {
        if let Some(session) = self.get(session_id) {
            if !session.is_ended() {
                return (session.caller == caller).then_some(session);
            }
        }
        let (inbound_tx, inbound_rx) = tokio::sync::mpsc::channel(HELD_SESSION_INBOUND_CAPACITY);
        let session = Arc::new(HeldSession::new(inbound_tx, caller));
        {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.insert(session_id.to_owned(), Arc::clone(&session));
        }
        let hub = hub.clone();
        let registry = self.clone();
        let session_id = session_id.to_owned();
        let task_session = Arc::clone(&session);
        tokio::spawn(async move {
            let mut io = HeldSessionIo {
                inbound: inbound_rx,
                session: task_session,
            };
            run_session(&hub, &mut io).await;
            io.session.mark_ended();
            // Retire the registry entry if it still names this session,
            // so a later POST starts fresh instead of feeding a corpse.
            let mut inner = registry
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if inner
                .get(&session_id)
                .is_some_and(|current| Arc::ptr_eq(current, &io.session))
            {
                inner.remove(&session_id);
            }
        });
        Some(session)
    }

    fn remove_for_caller(
        &self,
        session_id: &str,
        caller: &Option<VerifiedWorldCaller>,
    ) -> Option<Arc<HeldSession>> {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let matches = inner
            .get(session_id)
            .is_some_and(|session| session.caller.as_ref() == caller.as_ref());
        matches.then(|| inner.remove(session_id)).flatten()
    }
}

/// Decode a POST body into client frames. Two forms are accepted
/// (#18618): the binary length-prefixed batch (same bytes as the WSS
/// binary messages, chosen unless the content type is JSON) and a JSON
/// form — one frame object, an array of frame objects/strings, or
/// `{"frames": [...]}`. Returns `None` for a malformed or oversized
/// batch, matching the binary path's refusal.
fn decode_post_frames(headers: &HeaderMap, body: &Bytes) -> Option<Vec<Inbound>> {
    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("application/json"));
    if is_json {
        let value: serde_json::Value = serde_json::from_slice(body).ok()?;
        let items: Vec<serde_json::Value> = match value {
            serde_json::Value::Array(items) => items,
            serde_json::Value::Object(mut object) => match object.remove("frames") {
                Some(serde_json::Value::Array(items)) => items,
                Some(_) => return None,
                None => vec![serde_json::Value::Object(object)],
            },
            _ => return None,
        };
        let mut frames = Vec::with_capacity(items.len());
        for item in items {
            let text = match item {
                serde_json::Value::String(text) => text,
                other => other.to_string(),
            };
            if text.len() > MAX_FRAME_BYTES {
                return None;
            }
            frames.push(Inbound::Text(text));
        }
        return Some(frames);
    }
    let payloads = super::wss_https::split_post_batch(body)?;
    Some(
        payloads
            .into_iter()
            .map(carrier_payload_to_inbound)
            .collect(),
    )
}

/// `POST /id/session/{id}` — HTTPS fallback carrier, client→server batch
/// (#5811 §3.2, #8215, #18618). The batch feeds the session held
/// server-side under `{id}` (spawned by the first POST); the response is
/// a JSON object with the server→client `frames` the batch produced,
/// for the long-poll mode — the SSE stream carries the same frames for
/// streaming clients. Auth is the ID session header in the first
/// application frame — no TLS client cert, proxy header, or hostname is
/// read here (invariant 2: TLS is transport encryption only).
async fn https_session_post_handler(
    State(state): State<WorldWebState>,
    Path(session_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(hub) = state.hub else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(frames) = decode_post_frames(&headers, &body) else {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(serde_json::json!({"error": "oversized or malformed batch"})),
        )
            .into_response();
    };
    let caller = state.https_sessions.verify_caller(&headers);
    let session = state.https_sessions.get_or_spawn(&session_id, &hub, caller);
    let Some(session) = session else {
        return (
            StatusCode::OK,
            Json(serde_json::json!({
                "frames": [serde_json::json!({"type": "error", "message": "unknown world"}).to_string()],
                "session": session_id,
                "ended": true,
            })),
        )
            .into_response();
    };
    let before = session.head_seq();
    {
        let inbound = session
            .inbound
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let Some(inbound) = inbound else {
            return StatusCode::GONE.into_response();
        };
        for frame in frames {
            if inbound.send(frame).await.is_err() {
                return StatusCode::GONE.into_response();
            }
        }
    }
    // Long-poll drain: wait until the driver has answered this batch —
    // the log goes quiet — then return everything past `before`. The
    // quiet window keeps a slow first frame (join + snapshot) intact
    // while never holding the request for the session's lifetime.
    let mut produced = session.frames_after(before);
    let mut waited = std::time::Duration::ZERO;
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        waited += std::time::Duration::from_millis(25);
        let now = session.frames_after(before);
        let quiet = now.len() == produced.len();
        produced = now;
        if (quiet && !produced.is_empty())
            || session.is_ended()
            || waited >= std::time::Duration::from_secs(2)
        {
            break;
        }
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "frames": produced,
            "session": session_id,
            "ended": session.is_ended(),
        })),
    )
        .into_response()
}

/// `DELETE /id/session/{id}` — the HTTPS carrier's leave (#18618):
/// ends the held session the same way closing a WebSocket does.
/// Deleting an unknown session is a 404.
async fn https_session_delete_handler(
    State(state): State<WorldWebState>,
    Path(session_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if state.hub.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let caller = state.https_sessions.verify_caller(&headers);
    match state.https_sessions.remove_for_caller(&session_id, &caller) {
        Some(session) => {
            session.leave();
            StatusCode::NO_CONTENT.into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `GET /id/session/{id}/stream` — HTTPS fallback carrier, server→client
/// SSE stream (#5811 §4.1: SSE is one-way streaming; client→server stays
/// POST; #18618). Delivers the held session's frames as SSE events, each
/// with its sequence as the event `id`; a reconnect sends
/// `Last-Event-ID` and the stream resumes after that sequence, never
/// renumbering the session. A keepalive comment goes out about every
/// 15 seconds. An unknown (or already retired) session ID is a 404.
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
    let caller = state.https_sessions.verify_caller(&headers);
    if session.caller != caller {
        return StatusCode::NOT_FOUND.into_response();
    }
    let after = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    struct SseState {
        session: Arc<HeldSession>,
        next: u64,
        checked_gap: bool,
    }
    let stream = futures::stream::unfold(
        SseState {
            session,
            next: after,
            checked_gap: after == 0,
        },
        |mut state| async move {
            loop {
                if !state.checked_gap {
                    state.checked_gap = true;
                    if let Some(oldest_retained) = state.session.gap_before(state.next) {
                        let gap_frame = serde_json::json!({
                            "type": "gap_reset",
                            "after": state.next,
                            "oldest_retained": oldest_retained,
                        })
                        .to_string();
                        return Some((
                            Ok::<Event, std::convert::Infallible>(
                                Event::default().event("resnapshot").data(gap_frame),
                            ),
                            state,
                        ));
                    }
                }
                let (frame, ended) = state.session.frame_after(state.next);
                if let Some((seq, frame)) = frame {
                    state.next = seq;
                    return Some((
                        Ok::<Event, std::convert::Infallible>(
                            Event::default().id(seq.to_string()).data(frame),
                        ),
                        state,
                    ));
                }
                if ended {
                    return None;
                }
                let notified = state.session.notify.notified();
                tokio::pin!(notified);
                if notified.as_mut().enable() {
                    continue;
                }
                notified.await;
            }
        },
    );
    Sse::new(stream)
        .keep_alive(
            axum::response::sse::KeepAlive::new()
                .interval(std::time::Duration::from_secs(15))
                .text("keepalive"),
        )
        .into_response()
}

struct WsIo {
    sender: SplitSink<WebSocket, Message>,
    receiver: SplitStream<WebSocket>,
    /// Decoded text payloads from one multi-frame binary message, queued
    /// because [`SessionIo::recv`] yields a single inbound unit per call.
    pending: std::collections::VecDeque<Inbound>,
    inbound_format: WsInboundFormat,
    /// Negotiated profile and TLV metadata state for `id.postcard.v1`; `None`
    /// preserves the existing `id.v1` JSON carrier.
    postcard_profile: Option<PostcardProfileState>,
    caller: Option<VerifiedWorldCaller>,
    /// Sequence within this WebSocket's sole postcard response stream.
    next_postcard_sequence: u64,
    /// Server keepalive cadence (#18620): while `recv` waits, a Ping
    /// goes out on every tick. The first tick is one full interval
    /// after the socket opens (see `run_ws_session`).
    ping: tokio::time::Interval,
    /// A Ping has been sent and no Pong has come back yet. A second
    /// tick with this still set means the peer missed a whole
    /// interval to answer: the connection is dead, and `recv` reports
    /// it exactly the way a send failure is reported
    /// (`Inbound::Closed`).
    ///
    /// Decision (#18620, criterion 3): pong traffic does NOT count as
    /// session activity. Keepalive proves the *connection* is alive
    /// (and keeps intermediaries from reaping it); the session idle
    /// timeout in `SessionConfig` is a *presence* rule, and per the
    /// `SendDeadlineIo` rationale a peer kept present by transport
    /// keepalive alone would hold its hub permit and presence
    /// forever. Pongs therefore never surface from `recv` — only
    /// real frames re-arm the idle deadline.
    awaiting_pong: bool,
}

impl WsIo {
    fn postcard_response(&mut self, payload: Vec<u8>) -> Option<Vec<u8>> {
        let profile = self.postcard_profile.as_ref()?;
        let sequence = self.next_postcard_sequence;
        self.next_postcard_sequence = sequence.checked_add(1)?;
        profile.encode_response(payload, sequence)
    }
}

impl SessionIo for WsIo {
    async fn recv(&mut self) -> Inbound {
        if let Some(next) = self.pending.pop_front() {
            return next;
        }
        loop {
            tokio::select! {
                received = self.receiver.next() => match received {
                    Some(Ok(Message::Text(text)))
                        if self.inbound_format == WsInboundFormat::LengthPrefixedJson
                            && text.len() <= MAX_FRAME_BYTES =>
                    {
                        return Inbound::Text(text.to_string());
                    }
                    Some(Ok(Message::Text(_)))
                        if self.inbound_format == WsInboundFormat::LengthPrefixedJson =>
                    {
                        return Inbound::Oversized;
                    }
                    Some(Ok(Message::Text(_))) => return Inbound::Unsupported,
                    Some(Ok(Message::Binary(bytes))) => {
                        if let Some(profile) = self.postcard_profile.as_mut() {
                            match profile.handle_inbound(&bytes) {
                                PostcardInboundOutcome::DirectReply(reply) => {
                                    if self.sender.send(Message::Binary(reply.into())).await.is_err()
                                    {
                                        return Inbound::Closed;
                                    }
                                    continue;
                                }
                                PostcardInboundOutcome::ChunkBuffered { .. } => continue,
                                PostcardInboundOutcome::Data { inbound, .. }
                                | PostcardInboundOutcome::Rejected { inbound, .. } => {
                                    return inbound;
                                }
                            }
                        }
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
                    Some(Ok(Message::Pong(_))) => {
                        self.awaiting_pong = false;
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return Inbound::Closed,
                },
                _ = self.ping.tick() => {
                    if self.awaiting_pong {
                        // A full interval with no Pong: the peer is
                        // gone, however open the socket looks.
                        return Inbound::Closed;
                    }
                    if self.sender.send(Message::Ping(Bytes::new())).await.is_err() {
                        return Inbound::Closed;
                    }
                    self.awaiting_pong = true;
                }
            }
        }
    }

    async fn send(&mut self, frame: String) -> bool {
        if self.postcard_profile.is_some() {
            let Some(frame) = self.postcard_response(frame.into_bytes()) else {
                return false;
            };
            self.sender
                .send(Message::Binary(frame.into()))
                .await
                .is_ok()
        } else {
            self.sender.send(Message::Text(frame.into())).await.is_ok()
        }
    }

    fn supports_bytes(&self) -> bool {
        true
    }

    async fn send_bytes(&mut self, frame: Vec<u8>) -> bool {
        if self.postcard_profile.is_some() {
            let Some(frame) = self.postcard_response(frame) else {
                return false;
            };
            self.sender
                .send(Message::Binary(frame.into()))
                .await
                .is_ok()
        } else {
            self.sender
                .send(Message::Binary(frame.into()))
                .await
                .is_ok()
        }
    }

    fn authenticated_caller_jurisdiction(&self) -> Option<&str> {
        self.caller
            .as_ref()
            .map(|caller| caller.jurisdiction.as_str())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::{body::Body, http::Request};
    use ed25519_dalek::SigningKey;
    use id_caps::cap_baseline::{BaselineHistoryKind, BaselineStore, CapBaseline};
    use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
    use id_worlds::world::{
        JoinCapability, Participant, WorldCore, WorldHandle, WorldLimits, WorldProgram,
    };
    use id_worlds::world_session::WorldService;

    use id_directory::directory_auth::sign_request;

    use tokio_tungstenite::tungstenite::Message as ClientMessage;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
    use tower::ServiceExt as _;

    #[test]
    fn prometheus_bounds_keep_sub_millisecond_labels_distinct() {
        assert_eq!(prometheus_seconds_bound(10), "0.00001");
        assert_eq!(prometheus_seconds_bound(100), "0.0001");
        assert_eq!(prometheus_seconds_bound(500), "0.0005");
        assert_eq!(prometheus_seconds_bound(2_500), "0.0025");
        assert_eq!(prometheus_seconds_bound(1_000_000), "1");
        assert_eq!(prometheus_seconds_bound(2_500_000), "2.5");
    }

    fn lobby() -> WorldHandle {
        WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap())
    }

    #[tokio::test]
    async fn directory_rate_limit_reports_known_cooldown_and_omits_unknown_delay() {
        let known = anyhow::Error::new(Refusal::RateLimited("wait".to_owned()))
            .context(RetryAfterMs { remaining: 55_250 });
        let response = refusal_response(&known);
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[header::RETRY_AFTER], "56");
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"], "wait");
        assert_eq!(body["reason"], "rate_limited");
        assert_eq!(body["retry_after_ms"], 55_250);

        let unknown = anyhow::Error::new(Refusal::RateLimited("capacity".to_owned()));
        let response = refusal_response(&unknown);
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(!response.headers().contains_key(header::RETRY_AFTER));
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"], "capacity");
        assert_eq!(body["reason"], "rate_limited");
        assert!(body.get("retry_after_ms").is_none());
    }

    fn app(world: Option<WorldHandle>, admin_token: Option<&str>) -> axum::Router {
        world_routes().with_state(WorldWebState {
            hub: world.map(|world| {
                WorldHub::single(WorldService::new(world, admin_token.map(str::to_owned)))
            }),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
        })
    }

    const TEST_CALLER_CONTEXT_SECRET: &[u8; 32] = b"0123456789abcdef0123456789abcdef";
    const TEST_CALLER_CONTEXT_ISSUER: &str = "https://hosted.example";
    const TEST_CALLER_CONTEXT_AUDIENCE: &str = "world-service";

    fn test_caller_context(jurisdiction: &str) -> String {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        use sha2::Digest as _;

        fn hmac_sha256(secret: &[u8], message: &[u8]) -> [u8; 32] {
            let mut key = [0_u8; 64];
            key[..secret.len()].copy_from_slice(secret);
            let mut inner_pad = [0x36_u8; 64];
            let mut outer_pad = [0x5c_u8; 64];
            for index in 0..64 {
                inner_pad[index] ^= key[index];
                outer_pad[index] ^= key[index];
            }
            let mut inner = sha2::Sha256::new();
            inner.update(inner_pad);
            inner.update(message);
            let inner = inner.finalize();
            let mut outer = sha2::Sha256::new();
            outer.update(outer_pad);
            outer.update(inner);
            outer.finalize().into()
        }

        let issued_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let header = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&serde_json::json!({
                "alg": "HS256",
                "typ": id_worlds::world_caller_context::WORLD_CALLER_CONTEXT_TYPE,
            }))
            .unwrap(),
        );
        let claims = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&serde_json::json!({
                "iss": TEST_CALLER_CONTEXT_ISSUER,
                "aud": TEST_CALLER_CONTEXT_AUDIENCE,
                "sub": "0123456789abcdef0123456789abcdef",
                "jurisdiction": jurisdiction,
                "iat": issued_at,
                "exp": issued_at + id_worlds::world_caller_context::WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
            }))
            .unwrap(),
        );
        let signing_input = format!("{header}.{claims}");
        let signature = hmac_sha256(TEST_CALLER_CONTEXT_SECRET, signing_input.as_bytes());
        format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(signature))
    }

    fn forged_test_caller_context() -> String {
        let mut token = test_caller_context("us");
        let signature_start = token.rfind('.').unwrap() + 1;
        let replacement = if token.as_bytes()[signature_start] == b'A' {
            "B"
        } else {
            "A"
        };
        token.replace_range(signature_start..signature_start + 1, replacement);
        token
    }

    fn caller_context_sessions() -> HeldHttpsSessions {
        HeldHttpsSessions {
            inner: Arc::new(Mutex::new(std::collections::HashMap::new())),
            caller_context_config: Some(Arc::new(CallerContextConfig {
                secret: Arc::from(TEST_CALLER_CONTEXT_SECRET.as_slice()),
                issuer: Arc::from(TEST_CALLER_CONTEXT_ISSUER),
                audience: Arc::from(TEST_CALLER_CONTEXT_AUDIENCE),
            })),
            current_caller: None,
        }
    }

    async fn partitioned_test_hub() -> WorldHub {
        use id_worlds::world_hub::{HubLimits, OpenFuture, WorldOpener};

        struct PartitionedOpener(Arc<id_worlds::world_hub::testing::MemoryOpener>);

        impl WorldOpener for PartitionedOpener {
            fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
                self.0.open(name, create)
            }

            fn exists(&self, name: &str) -> bool {
                self.0.exists(name)
            }

            fn list(&self) -> Vec<String> {
                self.0.list()
            }

            fn partition(&self) -> Option<&str> {
                Some("us")
            }

            fn durable(&self) -> bool {
                self.0.durable()
            }
        }

        let hub = WorldHub::new(
            Arc::new(PartitionedOpener(
                id_worlds::world_hub::testing::MemoryOpener::new(false),
            )),
            Some("admin".to_owned()),
            "present",
            HubLimits::default(),
        );
        drop(hub.lease(Some("present"), Some("admin")).await.unwrap());
        hub
    }

    fn caller_context_app(hub: WorldHub) -> axum::Router {
        world_routes().with_state(WorldWebState {
            hub: Some(hub),
            cookie_secure: false,
            https_sessions: caller_context_sessions(),
        })
    }

    async fn connect_with_caller_context(
        addr: std::net::SocketAddr,
        join: serde_json::Value,
        caller_context: Option<&str>,
    ) -> Client {
        let mut request = format!("ws://{addr}/ws/world")
            .into_client_request()
            .unwrap();
        if let Some(caller_context) = caller_context {
            request.headers_mut().insert(
                "x-id-world-caller-context",
                axum::http::HeaderValue::from_str(caller_context).unwrap(),
            );
        }
        let (mut client, _) = tokio_tungstenite::connect_async(request).await.unwrap();
        client
            .send(ClientMessage::Text(join.to_string().into()))
            .await
            .unwrap();
        client
    }

    async fn post_session_with_caller_context(
        router: &axum::Router,
        session_id: &str,
        join: serde_json::Value,
        caller_context: Option<&str>,
    ) -> serde_json::Value {
        let mut request = Request::builder()
            .method("POST")
            .uri(format!("/id/session/{session_id}"))
            .header("content-type", "application/json");
        if let Some(caller_context) = caller_context {
            request = request.header("x-id-world-caller-context", caller_context);
        }
        let response = router
            .clone()
            .oneshot(request.body(Body::from(join.to_string())).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn first_https_session_frame(response: &serde_json::Value) -> serde_json::Value {
        serde_json::from_str(response["frames"][0].as_str().unwrap()).unwrap()
    }

    #[tokio::test]
    async fn hosted_caller_context_gates_websocket_sessions_before_world_lookup() {
        let addr = serve(caller_context_app(partitioned_test_hub().await)).await;
        let join = |world: &str| {
            serde_json::json!({
                "type": "join",
                "world": world,
                "capability": "invalid",
            })
        };

        let mut anonymous = connect_with_caller_context(addr, join("absent"), None).await;
        let anonymous = next_frame(&mut anonymous).await.unwrap();
        let mut forged =
            connect_with_caller_context(addr, join("absent"), Some(&forged_test_caller_context()))
                .await;
        let forged = next_frame(&mut forged).await.unwrap();
        let mut foreign =
            connect_with_caller_context(addr, join("absent"), Some(&test_caller_context("eu")))
                .await;
        let foreign = next_frame(&mut foreign).await.unwrap();
        let mut unknown_world =
            connect_with_caller_context(addr, join("absent"), Some(&test_caller_context("us")))
                .await;
        let unknown_world = next_frame(&mut unknown_world).await.unwrap();

        assert_eq!(anonymous["message"], "unknown world");
        assert_eq!(forged, anonymous);
        assert_eq!(foreign, anonymous);
        assert_eq!(unknown_world, anonymous);

        let mut matching =
            connect_with_caller_context(addr, join("present"), Some(&test_caller_context("us")))
                .await;
        let matching = next_frame(&mut matching).await.unwrap();
        assert_eq!(matching["message"], "join denied");
    }

    #[tokio::test]
    async fn hosted_caller_context_gates_https_fallback_sessions_before_world_lookup() {
        let router = caller_context_app(partitioned_test_hub().await);
        let join = |world: &str| {
            serde_json::json!({
                "type": "join",
                "world": world,
                "capability": "invalid",
            })
        };

        let anonymous =
            post_session_with_caller_context(&router, "anonymous", join("absent"), None).await;
        let forged = post_session_with_caller_context(
            &router,
            "forged",
            join("absent"),
            Some(&forged_test_caller_context()),
        )
        .await;
        let foreign = post_session_with_caller_context(
            &router,
            "foreign",
            join("absent"),
            Some(&test_caller_context("eu")),
        )
        .await;
        let unknown_world = post_session_with_caller_context(
            &router,
            "unknown",
            join("absent"),
            Some(&test_caller_context("us")),
        )
        .await;
        let anonymous_frame = first_https_session_frame(&anonymous);
        assert_eq!(anonymous_frame["message"], "unknown world");
        assert_eq!(first_https_session_frame(&forged), anonymous_frame);
        assert_eq!(first_https_session_frame(&foreign), anonymous_frame);
        assert_eq!(first_https_session_frame(&unknown_world), anonymous_frame);

        let matching = post_session_with_caller_context(
            &router,
            "matching",
            join("present"),
            Some(&test_caller_context("us")),
        )
        .await;
        assert_eq!(
            first_https_session_frame(&matching)["message"],
            "join denied"
        );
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
    async fn grant_page_projects_client_baseline_through_fixed_class_text() {
        let mut store = BaselineStore::new();
        store.insert(CapBaseline::establish(
            "world-a",
            "release-a",
            [id_caps::cap_class::CLASS_DEVICE_LOCATION.to_owned()]
                .into_iter()
                .collect(),
            id_caps::cap_class::CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-11-25T08:00:00Z",
        ));
        let request = Request::post("/api/world/grant-page")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::to_vec(&serde_json::json!({ "baseline_store": store })).unwrap(),
            ))
            .unwrap();
        let response = world_http_routes()
            .with_state(WorldWebState::default())
            .oneshot(request)
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["worlds"][0]["world_id"], "world-a");
        assert_eq!(value["worlds"][0]["current"][0]["class"], "device.location");
        assert_eq!(
            value["worlds"][0]["current"][0]["message"],
            "Use this device's location."
        );
        assert_eq!(value["worlds"][0]["history"][0]["kind"], "accept");
        assert_eq!(
            value["worlds"][0]["history"][0]["at"],
            "2026-11-25T08:00:00Z"
        );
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

    #[tokio::test]
    async fn current_release_preflight_requires_a_join_capability_and_does_not_admit() {
        let world = lobby();
        let (_, capability) = world
            .issue(
                "proof-reader".to_owned(),
                id_worlds::world::WorldScopes::GUEST,
            )
            .await
            .unwrap();
        let (before, _) = world.host_view().await.unwrap();
        let participants_before = before.participants;
        let router = app(Some(world.clone()), None);
        let unauthorized = router
            .clone()
            .oneshot(
                Request::get("/api/world/current-release?world=lobby")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

        let response = router
            .clone()
            .oneshot(
                Request::get("/api/world/current-release?world=lobby")
                    .header("authorization", format!("Bearer {}", capability.expose()))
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
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap();
        let proof: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(proof["active_module_hash"].is_null());
        assert!(proof["active_module_provenance"].is_null());

        let module = router
            .oneshot(
                Request::get(format!(
                    "/api/world/current-release/module?world=lobby&module_hash={}",
                    "ab".repeat(32)
                ))
                .header("authorization", format!("Bearer {}", capability.expose()))
                .body(Body::empty())
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(module.status(), StatusCode::CONFLICT);
        let (snapshot, _) = world.host_view().await.unwrap();
        assert!(
            snapshot.participants == participants_before,
            "preflight authenticates the capability without admitting a participant"
        );
    }

    #[tokio::test]
    async fn signed_release_preflight_binds_join_to_manifest_not_only_module_bytes() {
        use ed25519_dalek::SigningKey;
        use id_worlds::program_bundle::{
            CapabilityReleaseInputs, ProgramSpec, export_with_capability_release,
            release_manifest_identity,
        };
        use iroh_blobs::store::mem::MemStore;
        use std::collections::BTreeSet;

        let world = lobby();
        let signer = SigningKey::from_bytes(&[42; 32]);
        let trusted_publisher = signer.verifying_key().to_bytes();
        let service = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_trust_keys(vec![trusted_publisher]);
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm");
        let bundle = export_with_capability_release(
            wasm.to_vec(),
            ProgramSpec {
                name: "counter",
                version: 1,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            CapabilityReleaseInputs {
                requested: BTreeSet::from(["chat.say".to_owned()]),
                optional: BTreeSet::new(),
            },
            &signer,
        )
        .unwrap();
        let module_hash = bundle.manifest().content_hash.clone();
        service
            .install_bundle(Some("admin"), &bundle.to_bytes(), 7)
            .await
            .unwrap();
        let (_, capability) = world
            .issue(
                "verified-guest".to_owned(),
                id_worlds::world::WorldScopes::GUEST,
            )
            .await
            .unwrap();
        let hub = WorldHub::single(service);
        let router = world_routes().with_state(WorldWebState {
            hub: Some(hub.clone()),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
        });

        let proof_response = router
            .clone()
            .oneshot(
                Request::get("/api/world/current-release?world=lobby")
                    .header("authorization", format!("Bearer {}", capability.expose()))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(proof_response.status(), StatusCode::OK);
        let proof_body = axum::body::to_bytes(proof_response.into_body(), 64 * 1024)
            .await
            .unwrap();
        let proof: serde_json::Value = serde_json::from_slice(&proof_body).unwrap();
        assert_eq!(proof["active_module_hash"], module_hash);
        let build = &proof["active_module_provenance"]["build"];
        assert_eq!(build["publisher_trust"]["basis"], "signature_verified");
        assert!(build["release_proof_signature"].as_str().is_some());
        assert!(build["release_manifest"].as_str().is_some());

        let module_response = router
            .clone()
            .oneshot(
                Request::get(format!(
                    "/api/world/current-release/module?world=lobby&module_hash={module_hash}"
                ))
                .header("authorization", format!("Bearer {}", capability.expose()))
                .body(Body::empty())
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(module_response.status(), StatusCode::OK);
        let module_bytes = axum::body::to_bytes(module_response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&module_bytes[..], wasm);

        let first_release_identity =
            release_manifest_identity(build["release_manifest"].as_str().unwrap());
        let changed_bundle = export_with_capability_release(
            wasm.to_vec(),
            ProgramSpec {
                name: "counter",
                version: 2,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            CapabilityReleaseInputs {
                requested: BTreeSet::from(["chat.history".to_owned()]),
                optional: BTreeSet::new(),
            },
            &signer,
        )
        .unwrap();
        assert_eq!(changed_bundle.manifest().content_hash, module_hash);
        let changed_release_identity = release_manifest_identity(&changed_bundle.record().manifest);
        assert_ne!(first_release_identity, changed_release_identity);
        let update_result = hub
            .lease(Some("lobby"), None)
            .await
            .unwrap()
            .service()
            .update_bundle(Some("admin"), &changed_bundle.to_bytes(), 8, true)
            .await
            .unwrap();
        assert!(matches!(
            update_result,
            id_worlds::program_update::BundleUpdate::Applied { .. }
        ));

        // The payload hash did not change, but its signed capability
        // declaration did. Admission must bind both release components.
        let address = serve(router).await;
        let (participants_before, _) = world.host_view().await.unwrap();
        let mut missing_hash = connect(
            address,
            serde_json::json!({
                "type": "join",
                "capability": capability.expose(),
                "world": "lobby",
            }),
        )
        .await;
        let refused = next_frame(&mut missing_hash).await.unwrap();
        assert_eq!(refused["type"], "error", "{refused}");
        assert_eq!(refused["message"], "join denied", "{refused}");
        let close = tokio::time::timeout(std::time::Duration::from_secs(2), missing_hash.next())
            .await
            .expect("server must flush a close frame after its admission error");
        assert!(
            matches!(close, Some(Ok(ClientMessage::Close(_)))),
            "{close:?}"
        );

        let mut stale = connect(
            address,
            serde_json::json!({
                "type": "join",
                "capability": capability.expose(),
                "expected_module_hash": module_hash,
                "expected_release_identity": first_release_identity,
            }),
        )
        .await;
        let refused = next_frame(&mut stale).await.unwrap();
        assert_eq!(refused["type"], "error", "{refused}");
        assert_eq!(refused["message"], "join denied", "{refused}");
        let _ = stale.close(None).await;
        let (participants_after, _) = world.host_view().await.unwrap();
        assert_eq!(
            participants_after.participants,
            participants_before.participants
        );

        let mut missing = connect(
            address,
            serde_json::json!({
                "type": "join",
                "capability": capability.expose(),
                "expected_module_hash": module_hash,
            }),
        )
        .await;
        let refused = next_frame(&mut missing).await.unwrap();
        assert_eq!(refused["type"], "error", "{refused}");
        assert_eq!(refused["message"], "join denied", "{refused}");
        let _ = missing.close(None).await;

        let mut client = connect(
            address,
            serde_json::json!({
                "type": "join",
                "capability": capability.expose(),
                "expected_module_hash": module_hash,
                "expected_release_identity": changed_release_identity,
            }),
        )
        .await;
        assert_eq!(next_frame(&mut client).await.unwrap()["type"], "snapshot");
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
            hub: Some(WorldHub::single(service)),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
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

    async fn post_session(
        router: &axum::Router,
        session_id: &str,
        content_type: &str,
        body: Body,
    ) -> serde_json::Value {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/id/session/{session_id}"))
                    .header("content-type", content_type)
                    .body(body)
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// Collect SSE text from a stream response until `needle` appears in
    /// the accumulated body or the deadline passes; returns what arrived.
    async fn collect_sse(response: axum::response::Response, needle: &str) -> String {
        assert_eq!(response.status(), StatusCode::OK);
        let mut stream = response.into_body().into_data_stream();
        let mut text = String::new();
        while !text.contains(needle) {
            let next = tokio::time::timeout(std::time::Duration::from_secs(5), stream.next()).await;
            match next {
                Ok(Some(Ok(chunk))) => text.push_str(&String::from_utf8_lossy(&chunk)),
                _ => break,
            }
        }
        text
    }

    async fn get_stream(
        router: &axum::Router,
        session_id: &str,
        last_event_id: Option<u64>,
    ) -> axum::response::Response {
        let mut builder = Request::builder()
            .method("GET")
            .uri(format!("/id/session/{session_id}/stream"));
        if let Some(id) = last_event_id {
            builder = builder.header("last-event-id", id.to_string());
        }
        router
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    /// #18618: the HTTPS fallback session is held server-side — a join
    /// in one POST is still joined in the next, the SSE stream replays
    /// and follows the same frames with sequence ids, a reconnect
    /// resumes after `Last-Event-ID`, and DELETE is the leave.
    #[tokio::test]
    async fn https_fallback_held_session_posts_stream_resume_and_leave() {
        use crate::wss_https::encode_carrier_frame;
        let world = lobby();
        let router = app(Some(world.clone()), Some("admin"));
        let (_, capability) = world
            .issue(
                "https-guest".to_owned(),
                id_worlds::world::WorldScopes::GUEST,
            )
            .await
            .unwrap();

        // Join via the JSON form of the POST batch.
        let joined = post_session(
            &router,
            "held.test",
            "application/json",
            Body::from(
                serde_json::json!({"type": "join", "capability": capability.expose()}).to_string(),
            ),
        )
        .await;
        let frames = joined["frames"].as_array().unwrap();
        assert!(
            frames
                .iter()
                .any(|frame| frame.as_str().is_some_and(|f| f.contains("\"snapshot\""))),
            "join must answer a snapshot: {joined}"
        );
        assert_eq!(joined["ended"], false);

        // A second POST feeds the SAME session (no re-join): the chat is
        // answered by the held session's broadcast.
        let chat = encode_carrier_frame(br#"{"type":"chat","text":"hello-held"}"#).unwrap();
        let answered = post_session(
            &router,
            "held.test",
            "application/octet-stream",
            Body::from(chat),
        )
        .await;
        assert!(
            answered["frames"]
                .as_array()
                .unwrap()
                .iter()
                .any(|frame| frame.as_str().is_some_and(|f| f.contains("hello-held"))),
            "held session must answer the chat: {answered}"
        );

        // The SSE stream replays the session's frames with ids.
        let replayed =
            collect_sse(get_stream(&router, "held.test", None).await, "hello-held").await;
        assert!(replayed.contains("id:"), "SSE events carry ids: {replayed}");
        let last_id: u64 = replayed
            .lines()
            .filter_map(|line| line.strip_prefix("id:"))
            .filter_map(|id| id.trim().parse().ok())
            .max()
            .unwrap();

        // Resume after Last-Event-ID: only newer frames arrive.
        let chat2 = encode_carrier_frame(br#"{"type":"chat","text":"second-held"}"#).unwrap();
        post_session(
            &router,
            "held.test",
            "application/octet-stream",
            Body::from(chat2),
        )
        .await;
        let resumed = collect_sse(
            get_stream(&router, "held.test", Some(last_id)).await,
            "second-held",
        )
        .await;
        assert!(
            !resumed.contains("hello-held"),
            "resume must not replay frames at or before Last-Event-ID: {resumed}"
        );

        // DELETE is the leave: the stream then 404s, like any unknown ID.
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/id/session/held.test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let gone = get_stream(&router, "held.test", None).await;
        assert_eq!(gone.status(), StatusCode::NOT_FOUND);
        let unknown = get_stream(&router, "never.existed", None).await;
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    }

    /// #18618 stall check, corrected by the #18817 diagnosis: the old
    /// carrier drained replies from a capacity-64 channel after the
    /// session ended, so a batch producing more than 64 replies could
    /// stall until the send deadline. The held session's send path is an
    /// append to its frame log — it never blocks on a reader — so 100
    /// submitted frames must produce 100 replies in the log without
    /// stalling.
    ///
    /// The replies are NOT all chat events, and expecting them to be was
    /// the #18817 defect (in the test, not the driver): world chat is
    /// rate-limited per participant by design (`CHAT_RATE_BURST` = 50
    /// per `CHAT_RATE_WINDOW` = 10s in id-worlds' world core, enforced
    /// by the abuse evaluator in `prepare_chat`). The first 50 chats of
    /// a burst are admitted as events; the rest are refused, and each
    /// refusal is answered directly with a `rate_limited` error frame
    /// (#20616; accepted events reach the sender through the broadcast
    /// branch, so exactly one reply per chat lands in the log either
    /// way). Lane 1811-B-DW's run-level evidence — exactly 51 of 100
    /// chats appearing as events, deterministically, across two runs —
    /// is the burst plus ~one window refill, not frame loss in the
    /// session driver.
    ///
    /// The frames also travel in bounded POST batches (#18817, shape
    /// adopted from PR #18819): one POST is capped at
    /// `wss_https::MAX_FRAMES_PER_POST` frames by the carrier protocol,
    /// and a single 100-frame POST is refused 413, asserted below.
    #[tokio::test]
    async fn https_fallback_batch_beyond_sixty_four_replies_does_not_stall() {
        use crate::wss_https::{MAX_FRAMES_PER_POST, encode_carrier_frame};
        use futures_util::StreamExt as _;
        let world = lobby();
        let router = app(Some(world.clone()), Some("admin"));
        let (_, capability) = world
            .issue(
                "bulk-guest".to_owned(),
                id_worlds::world::WorldScopes::GUEST,
            )
            .await
            .unwrap();
        post_session(
            &router,
            "bulk.test",
            "application/json",
            Body::from(
                serde_json::json!({"type": "join", "capability": capability.expose()}).to_string(),
            ),
        )
        .await;
        let mut all_frames = Vec::new();
        for index in 0..100 {
            let frame = format!(r#"{{"type":"chat","text":"bulk-{index}"}}"#);
            all_frames.extend_from_slice(&encode_carrier_frame(frame.as_bytes()).unwrap());
        }
        // One POST carrying all 100 frames exceeds the carrier's
        // per-POST frame bound and is refused, answering nothing.
        let oversized = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/id/session/bulk.test")
                    .header("content-type", "application/octet-stream")
                    .body(Body::from(all_frames.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);
        // The same 100 chats in bounded batches. Every POST is accepted
        // and the session stays alive; the replies themselves are
        // counted once, from the frame log's SSE replay below (the log
        // is the ground truth — POST long-poll windows and the stream
        // are two views of it).
        let mut last_answered = serde_json::Value::Null;
        for chunk in (0..100).collect::<Vec<_>>().chunks(MAX_FRAMES_PER_POST) {
            let mut batch = Vec::new();
            for &index in chunk {
                let frame = format!(r#"{{"type":"chat","text":"bulk-{index}"}}"#);
                batch.extend_from_slice(&encode_carrier_frame(frame.as_bytes()).unwrap());
            }
            last_answered = post_session(
                &router,
                "bulk.test",
                "application/octet-stream",
                Body::from(batch),
            )
            .await;
        }
        assert_eq!(
            last_answered["ended"],
            serde_json::json!(false),
            "the held session must still be alive after the burst: {last_answered}"
        );
        // Drain the replay until every chat has its one reply: an event
        // for each admitted chat, a `rate_limited` error frame for each
        // refused one (#20616).
        let response = get_stream(&router, "bulk.test", None).await;
        assert_eq!(response.status(), StatusCode::OK);
        let mut stream = response.into_body().into_data_stream();
        let mut text = String::new();
        let count_replies = |text: &str| {
            let events = (0..100)
                .filter(|index| text.contains(&format!("bulk-{index}\"")))
                .count();
            let refusals = text.matches("rate_limited").count();
            (events, refusals)
        };
        loop {
            let (events, refusals) = count_replies(&text);
            if events + refusals >= 100 {
                break;
            }
            let next = tokio::time::timeout(std::time::Duration::from_secs(5), stream.next()).await;
            match next {
                Ok(Some(Ok(chunk))) => text.push_str(&String::from_utf8_lossy(&chunk)),
                _ => break,
            }
        }
        let (events, refusals) = count_replies(&text);
        assert!(
            events >= 50,
            "the 50-chat burst allowance must be admitted as events, got {events} events \
             and {refusals} refusals"
        );
        assert!(
            refusals >= 1,
            "chats past the burst allowance must be refused visibly, got {events} events \
             and {refusals} refusals"
        );
        assert_eq!(
            events + refusals,
            100,
            "every one of the 100 chats must be answered exactly once in the held \
             session's frame log ({events} events + {refusals} refusals) — the log \
             growing past the old 64-deep drain without stalling is the #18618 oracle"
        );
    }

    #[tokio::test]
    async fn https_fallback_sse_signals_gap_reset_when_last_event_id_evicted() {
        let session = {
            let (tx, _rx) = tokio::sync::mpsc::channel(HELD_SESSION_INBOUND_CAPACITY);
            let s = Arc::new(HeldSession::new(tx, None));
            // Record more than MAX_HELD_SESSION_FRAMES so sequence 1..=5 are evicted.
            for seq in 1..=(MAX_HELD_SESSION_FRAMES + 5) {
                s.record(format!(r#"{{"type":"chat","n":{seq}}}"#));
            }
            s
        };
        assert_eq!(session.gap_before(1), Some(6));
        assert_eq!(session.gap_before(4), Some(6));
        assert_eq!(session.gap_before(5), None);
        assert_eq!(session.gap_before(6), None);

        // Verify the router SSE handler emits `event: resnapshot` + `gap_reset` before retained tail.
        let state = WorldWebState {
            hub: Some(WorldHub::single(WorldService::new(
                lobby(),
                Some("admin".to_owned()),
            ))),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
        };
        state
            .https_sessions
            .inner
            .lock()
            .unwrap()
            .insert("gap.test".to_owned(), session);
        let gap_router = axum::Router::new()
            .route(
                "/id/session/{id}/stream",
                axum::routing::get(https_session_sse_handler),
            )
            .with_state(state);
        let resp = gap_router
            .oneshot(
                Request::builder()
                    .uri("/id/session/gap.test/stream")
                    .header("last-event-id", "1")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let sse = collect_sse(resp, "\"n\":6").await;
        assert!(
            sse.contains("event: resnapshot")
                && sse.contains("\"type\":\"gap_reset\"")
                && sse.contains("\"oldest_retained\":6"),
            "evicted Last-Event-ID must emit resnapshot/gap_reset before retained frames: {sse}"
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

    #[tokio::test]
    async fn registered_subprotocol_selects_its_adapter() {
        let mut adapters = WorldWsAdapterRegistry::default();
        adapters
            .register("test.binary.v1", |_, mut socket| async move {
                socket
                    .send(Message::Text("test adapter selected".into()))
                    .await
                    .unwrap();
            })
            .unwrap();
        let router =
            world_routes_at_with_adapters("/ws/world", adapters).with_state(WorldWebState {
                hub: Some(WorldHub::single(WorldService::new(lobby(), None))),
                ..WorldWebState::default()
            });
        let addr = serve(router).await;
        let mut request = format!("ws://{addr}/ws/world")
            .into_client_request()
            .unwrap();
        request.headers_mut().insert(
            axum::http::header::SEC_WEBSOCKET_PROTOCOL,
            axum::http::HeaderValue::from_static("test.binary.v1"),
        );
        let (mut client, response) = tokio_tungstenite::connect_async(request).await.unwrap();
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::SEC_WEBSOCKET_PROTOCOL)
                .unwrap(),
            "test.binary.v1"
        );
        let frame = client.next().await.unwrap().unwrap();
        assert_eq!(frame, ClientMessage::Text("test adapter selected".into()));
    }

    #[tokio::test]
    async fn requested_unregistered_subprotocol_is_rejected() {
        let router = world_routes_at("/ws/world").with_state(WorldWebState {
            hub: Some(WorldHub::single(WorldService::new(lobby(), None))),
            ..WorldWebState::default()
        });
        let addr = serve(router).await;
        let mut request = format!("ws://{addr}/ws/world")
            .into_client_request()
            .unwrap();
        request.headers_mut().insert(
            axum::http::header::SEC_WEBSOCKET_PROTOCOL,
            axum::http::HeaderValue::from_static("not.registered.v1"),
        );
        let error = tokio_tungstenite::connect_async(request).await.unwrap_err();
        let tokio_tungstenite::tungstenite::Error::Http(response) = error else {
            panic!("expected HTTP rejection for an unregistered protocol");
        };
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    /// The world routes with a 50 ms keepalive interval, so the
    /// #18620 tests run in milliseconds instead of the production
    /// 30 s cadence.
    fn short_ping_app(world: WorldHandle) -> axum::Router {
        async fn short_handler(
            State(state): State<WorldWebState>,
            ws: WebSocketUpgrade,
        ) -> Response {
            let Some(hub) = state.hub else {
                return StatusCode::NOT_FOUND.into_response();
            };
            ws.on_upgrade(move |socket| async move {
                run_ws_session(&hub, socket, std::time::Duration::from_millis(50)).await;
            })
        }
        axum::Router::new()
            .route("/ws/world", axum::routing::get(short_handler))
            .with_state(WorldWebState {
                hub: Some(WorldHub::single(WorldService::new(world, None))),
                cookie_secure: false,
                https_sessions: HeldHttpsSessions::default(),
            })
    }

    #[tokio::test]
    async fn server_sends_keepalive_pings_and_a_ponging_peer_stays_connected() {
        let addr = serve(short_ping_app(lobby())).await;
        let (mut client, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world"))
            .await
            .unwrap();
        // The server pings on its interval even before any join frame.
        let mut saw_ping = false;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !saw_ping && std::time::Instant::now() < deadline {
            let next = tokio::time::timeout(std::time::Duration::from_millis(250), client.next())
                .await
                .expect("client stream stalled")
                .expect("server closed the socket instead of pinging")
                .unwrap();
            if let ClientMessage::Ping(payload) = next {
                saw_ping = true;
                client.send(ClientMessage::Pong(payload)).await.unwrap();
            }
        }
        assert!(saw_ping, "no server Ping arrived within 2 s");
        // A peer that keeps answering pongs is not closed: poll across
        // several more intervals and expect pings, never a close.
        let mut closed = false;
        let end = std::time::Instant::now() + std::time::Duration::from_millis(220);
        while std::time::Instant::now() < end {
            match tokio::time::timeout(std::time::Duration::from_millis(120), client.next()).await {
                Ok(Some(Ok(ClientMessage::Ping(payload)))) => {
                    client.send(ClientMessage::Pong(payload)).await.unwrap();
                }
                Ok(Some(Ok(ClientMessage::Pong(_)))) => {}
                Ok(Some(Ok(ClientMessage::Close(_)) | Err(_)) | None) => closed = true,
                Ok(Some(Ok(other))) => panic!("unexpected frame: {other:?}"),
                Err(_) => {}
            }
        }
        assert!(!closed, "a ponging peer was closed by the keepalive");
    }

    #[tokio::test]
    async fn a_missed_pong_closes_the_session_like_a_send_failure() {
        let addr = serve(short_ping_app(lobby())).await;
        let (mut client, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world"))
            .await
            .unwrap();
        // Never poll: tungstenite answers pings only when polled, so
        // every server ping goes unanswered. The server must give up
        // after one full missed interval and close the socket.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut terminated = false;
        while std::time::Instant::now() < deadline && !terminated {
            match tokio::time::timeout(std::time::Duration::from_millis(250), client.next()).await {
                Ok(Some(Ok(ClientMessage::Close(_)) | Err(_)) | None) => terminated = true,
                Ok(Some(Ok(_))) => {}
                Err(_) => {}
            }
        }
        assert!(terminated, "server kept a peer that never answered a ping");
    }

    async fn next_frame(client: &mut Client) -> Option<serde_json::Value> {
        // An upload takes several seconds in a debug build, so 5 s was too
        // tight. The deadline still bounds a real hang.
        loop {
            let next = tokio::time::timeout(std::time::Duration::from_mins(1), client.next())
                .await
                .expect("timed out waiting for a world frame");
            match next? {
                Ok(ClientMessage::Text(text)) => {
                    return Some(serde_json::from_str(&text).unwrap());
                }
                Ok(ClientMessage::Close(_)) | Err(_) => return None,
                // Server keepalive (#18620): answer the ping and keep
                // waiting for a world frame.
                Ok(ClientMessage::Ping(payload)) => {
                    client.send(ClientMessage::Pong(payload)).await.unwrap();
                }
                Ok(ClientMessage::Pong(_)) => {}
                Ok(other) => panic!("unexpected frame: {other:?}"),
            }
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

    /// A join bound to the module the test just installed (#19253).
    fn join_module(capability: &JoinCapability, module_hash: &str) -> serde_json::Value {
        let mut frame = join(capability, None);
        frame["expected_module_hash"] = serde_json::json!(module_hash);
        frame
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
            hub: Some(hub),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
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
            hub: Some(hub.pinned_to("arena")),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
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

    /// Oracle: the registered postcard WebSocket subprotocol negotiates its
    /// token and passes one canonical #5808 direct frame into the existing
    /// world session, which must return the same JSON snapshot as `id.v1`.
    #[tokio::test]
    async fn postcard_subprotocol_accepts_canonical_direct_frame() {
        let world = lobby();
        let (_, capability) = world
            .issue(
                "postcard-guest".to_owned(),
                id_worlds::world::WorldScopes::GUEST,
            )
            .await
            .unwrap();
        let addr = serve(app(Some(world), None)).await;
        let mut request = format!("ws://{addr}/ws/world")
            .into_client_request()
            .unwrap();
        request.headers_mut().insert(
            axum::http::header::SEC_WEBSOCKET_PROTOCOL,
            axum::http::HeaderValue::from_static("id.postcard.v1"),
        );
        let (mut client, response) = tokio_tungstenite::connect_async(request).await.unwrap();
        assert_eq!(
            response
                .headers()
                .get(axum::http::header::SEC_WEBSOCKET_PROTOCOL)
                .unwrap(),
            "id.postcard.v1"
        );

        let payload = join(&capability, None).to_string().into_bytes();
        let bytes = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: [7; 32],
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: Vec::new(),
            payload,
        }
        .encode()
        .unwrap();
        client
            .send(ClientMessage::Binary(bytes.into()))
            .await
            .unwrap();
        let Some(Ok(ClientMessage::Binary(bytes))) = client.next().await else {
            panic!("postcard world response must be a binary frame");
        };
        let response = FrameV1::decode(&bytes).expect("server response is canonical FrameV1");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&response.payload).unwrap()["type"],
            "snapshot"
        );
    }

    /// Oracle: the postcard WebSocket carrier returns each world-session
    /// response as one canonical direct frame with a nonzero server endpoint
    /// ID; the enclosed payload remains the same JSON server frame as `id.v1`.
    #[tokio::test]
    async fn postcard_subprotocol_returns_versioned_server_frame() {
        let world = lobby();
        let (_, capability) = world
            .issue(
                "postcard-reply-guest".to_owned(),
                id_worlds::world::WorldScopes::GUEST,
            )
            .await
            .unwrap();
        let addr = serve(app(Some(world), None)).await;
        let mut request = format!("ws://{addr}/ws/world")
            .into_client_request()
            .unwrap();
        request.headers_mut().insert(
            axum::http::header::SEC_WEBSOCKET_PROTOCOL,
            axum::http::HeaderValue::from_static("id.postcard.v1"),
        );
        let (mut client, _) = tokio_tungstenite::connect_async(request).await.unwrap();

        let payload = join(&capability, None).to_string().into_bytes();
        let request_frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: [7; 32],
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: Vec::new(),
            payload,
        }
        .encode()
        .unwrap();
        client
            .send(ClientMessage::Binary(request_frame.into()))
            .await
            .unwrap();

        let Some(Ok(ClientMessage::Binary(bytes))) = client.next().await else {
            panic!("postcard world response must be a binary frame");
        };
        let response = FrameV1::decode(&bytes).expect("server response is canonical FrameV1");
        assert_eq!(response.endpoint_kind(), Ok(FrameKind::Direct));
        assert_eq!(response.flags, 0);
        assert_ne!(response.sender, [0; 32], "server endpoint ID is present");
        assert_ne!(response.sender, [7; 32], "response identifies the server");
        assert_eq!(response.recipient, Some([7; 32]));
        assert_eq!(response.stream_id, POSTCARD_STREAM_ID);
        assert_eq!(response.sequence, 0);
        assert_eq!(response.timestamp_ms, 0);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&response.payload).unwrap()["type"],
            "snapshot"
        );

        let chat = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: [7; 32],
            recipient: None,
            stream_id: 0,
            sequence: 1,
            timestamp_ms: 0,
            extensions: Vec::new(),
            payload: br#"{"type":"chat","text":"postcard reply"}"#.to_vec(),
        }
        .encode()
        .unwrap();
        client
            .send(ClientMessage::Binary(chat.into()))
            .await
            .unwrap();
        let Some(Ok(ClientMessage::Binary(bytes))) = client.next().await else {
            panic!("postcard event must be a binary frame");
        };
        let event = FrameV1::decode(&bytes).expect("event response is canonical FrameV1");
        assert_eq!(event.recipient, response.recipient);
        assert_eq!(
            event.sender, response.sender,
            "server identity stays stable"
        );
        assert_eq!(event.stream_id, response.stream_id);
        assert_eq!(event.sequence, 1, "server sequence advances per response");
        let event_payload = serde_json::from_slice::<serde_json::Value>(&event.payload).unwrap();
        assert_eq!(event_payload["type"], "event");
        assert!(event_payload.to_string().contains("postcard reply"));
    }

    /// Oracle: live `id.postcard.v1` WebSocket negotiates all four v1 profiles
    /// via `FrameKind::CapabilityNegotiation`, returns `CapabilityAccept`, and
    /// accepts/replies with profile-tagged canonical `FrameV1` frames.
    #[tokio::test]
    async fn oracle_postcard_ws_negotiates_all_four_profiles_end_to_end() {
        use id_sync::profile_negotiation::{
            FrameMetadata, InterestScope, NegotiationConfig, ProfileSession, QosTier, SessionRole,
            SyncState, WireProfile,
        };

        let world = lobby();
        let addr = serve(app(Some(world.clone()), None)).await;

        for profile in [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ] {
            let (_, capability) = world
                .issue(
                    format!("ws-profile-{profile:?}"),
                    id_worlds::world::WorldScopes::GUEST,
                )
                .await
                .unwrap();
            let mut request = format!("ws://{addr}/ws/world")
                .into_client_request()
                .unwrap();
            request.headers_mut().insert(
                axum::http::header::SEC_WEBSOCKET_PROTOCOL,
                axum::http::HeaderValue::from_static("id.postcard.v1"),
            );
            let (mut ws, _) = tokio_tungstenite::connect_async(request).await.unwrap();

            let mut client = ProfileSession::new(
                SessionRole::Initiator,
                NegotiationConfig::for_profile(profile),
                false,
            )
            .unwrap();
            let hello = client
                .start_hello([5; 32], None, 0, [profile.wire() + 1; 16])
                .unwrap()
                .encode()
                .unwrap();
            ws.send(ClientMessage::Binary(hello.into())).await.unwrap();
            let Some(Ok(ClientMessage::Binary(accept_bytes))) = ws.next().await else {
                panic!("expected binary CapabilityAccept for {profile:?}");
            };
            let negotiated = client.handle_response_bytes(&accept_bytes).unwrap();
            assert_eq!(negotiated.profile(), profile);

            let interest = if profile == WireProfile::Thin {
                Some(InterestScope::SingleRoom("lobby".to_owned()))
            } else {
                Some(InterestScope::Global)
            };
            let meta = FrameMetadata {
                profile,
                qos: QosTier::ControlCritical,
                sync_state: SyncState::Live,
                interest,
            };
            let join_bytes = negotiated
                .encode_frame(
                    FrameKind::Direct,
                    0,
                    [5; 32],
                    None,
                    0,
                    0,
                    0,
                    &meta,
                    Vec::new(),
                    join(&capability, None).to_string().into_bytes(),
                )
                .unwrap();
            ws.send(ClientMessage::Binary(join_bytes.into()))
                .await
                .unwrap();
            let Some(Ok(ClientMessage::Binary(reply_bytes))) = ws.next().await else {
                panic!("expected binary snapshot reply for {profile:?}");
            };
            let (reply_frame, reply_meta) = negotiated.decode_frame(&reply_bytes).unwrap();
            assert_eq!(reply_meta.profile, profile);
            let body: serde_json::Value = serde_json::from_slice(&reply_frame.payload).unwrap();
            assert_eq!(body["type"], "snapshot");
        }
    }

    /// Oracle: live `id.postcard.v1` WebSocket responds with a canonical
    /// `CapabilityReject` frame directly on the socket for mismatched minor.
    #[tokio::test]
    async fn oracle_postcard_ws_returns_capability_reject_on_mismatched_minor() {
        use id_sync::profile_negotiation::{
            NegotiationConfig, NegotiationError, ProfileSession, SessionRole, WireProfile,
        };
        use id_sync::wire_frame::ErrorCode;

        let world = lobby();
        let addr = serve(app(Some(world), None)).await;
        let mut request = format!("ws://{addr}/ws/world")
            .into_client_request()
            .unwrap();
        request.headers_mut().insert(
            axum::http::header::SEC_WEBSOCKET_PROTOCOL,
            axum::http::HeaderValue::from_static("id.postcard.v1"),
        );
        let (mut ws, _) = tokio_tungstenite::connect_async(request).await.unwrap();

        let bad_minor_cfg = NegotiationConfig {
            schema_minor: 2,
            min_schema_minor: 2,
            offered_profiles: vec![WireProfile::Standard],
            required_min_profile: WireProfile::Standard,
            capabilities: WireProfile::Standard.capabilities_mask(),
            max_frame_bytes: 65_536,
            min_frame_bytes: 256,
        };
        let mut client = ProfileSession::new(SessionRole::Initiator, bad_minor_cfg, false).unwrap();
        let hello = client
            .start_hello([8; 32], None, 0, [0x77; 16])
            .unwrap()
            .encode()
            .unwrap();
        ws.send(ClientMessage::Binary(hello.into())).await.unwrap();
        let Some(Ok(ClientMessage::Binary(reject_bytes))) = ws.next().await else {
            panic!("expected binary CapabilityReject");
        };
        match client.handle_response_bytes(&reject_bytes) {
            Err(NegotiationError::RemoteRejected { code, .. }) => {
                assert_eq!(code, ErrorCode::NoCommonVersion as u8);
            }
            other => panic!("expected RemoteRejected(NoCommonVersion), got {other:?}"),
        }
    }

    /// Oracle: the adapter accepts exactly the direct-message frames whose
    /// flags are zero; every other assigned or unknown kind and every flag
    /// bit is rejected before the session sees an application payload.
    proptest::proptest! {
        #[test]
        fn postcard_inbound_accepts_only_unflagged_direct_frames(
            kind in 0_u16..=7,
            flags in 0_u8..=u8::MAX,
        ) {
            let frame = FrameV1 {
                major: SCHEMA_MAJOR,
                minor: 0,
                kind,
                flags,
                sender: [3; 32],
                recipient: None,
                stream_id: 0,
                sequence: 0,
                timestamp_ms: 0,
                extensions: Vec::new(),
                payload: b"{}".to_vec(),
            };
            let bytes = frame.encode().expect("small test frame encodes");
            let (inbound, sender) = postcard_payload_to_inbound(&bytes);
            proptest::prop_assert_eq!(
                matches!(inbound, Inbound::Text(_)),
                kind == FrameKind::Direct.wire() && flags == 0,
            );
            proptest::prop_assert_eq!(
                sender,
                (kind == FrameKind::Direct.wire() && flags == 0).then_some([3; 32]),
            );
        }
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
            hub: Some(WorldHub::single(service)),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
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
        let mut player = connect(
            addr,
            join_module(&capability, installed["module_hash"].as_str().unwrap()),
        )
        .await;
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
            hub: Some(WorldHub::single(service)),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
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
        let mut player = connect(
            addr,
            join_module(&capability, compiled["module_hash"].as_str().unwrap()),
        )
        .await;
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
            hub: Some(WorldHub::single(service)),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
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
        let mut player = connect(
            addr,
            join_module(&capability, installed["module_hash"].as_str().unwrap()),
        )
        .await;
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
            hub: Some(WorldHub::single(service)),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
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
        let mut player = connect(
            addr,
            join_module(&capability, compiled["module_hash"].as_str().unwrap()),
        )
        .await;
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
            hub: Some(WorldHub::single(WorldService::new(lobby(), None))),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
        }))
        .await;
        let addr_b = serve(world_routes_at("/ws/arena").with_state(WorldWebState {
            hub: Some(WorldHub::single(WorldService::new(lobby(), None))),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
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
            hub: Some(WorldHub::single(WorldService::new(lobby(), None))),
            cookie_secure: false,
            https_sessions: HeldHttpsSessions::default(),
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

    #[tokio::test]
    async fn admin_secret_is_accepted_the_same_way_on_all_admin_routes() {
        // #18622: invite and host-view originally read only
        // x-world-admin-token, metrics only Authorization: Bearer.
        // Every admin route now accepts both spellings.
        let app = app(Some(lobby()), Some("s3cret"));

        // Metrics via the dedicated header (was: Bearer only).
        let metrics = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/world/metrics")
                    .header("x-world-admin-token", "s3cret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(metrics.status(), StatusCode::OK);

        // Metrics via Bearer still works.
        let metrics = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/world/metrics")
                    .header("authorization", "Bearer s3cret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(metrics.status(), StatusCode::OK);

        // Host view via Bearer (was: header only).
        let host_view = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/world/host-view")
                    .header("authorization", "Bearer s3cret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(host_view.status(), StatusCode::OK);

        // Invite via Bearer (was: header only) — a well-formed invite
        // body with the right secret is accepted.
        let invite = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/world/invite")
                    .header("content-type", "application/json")
                    .header("authorization", "Bearer s3cret")
                    .body(Body::from(r#"{"display_name":"guest"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(invite.status(), StatusCode::OK);

        // And a wrong secret is still refused in either spelling.
        let metrics = app
            .oneshot(
                Request::builder()
                    .uri("/api/world/metrics")
                    .header("x-world-admin-token", "wrong")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(metrics.status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn openapi_document_matches_the_registered_world_routes() {
        // #18622: contract/world-openapi.v1.json describes the world
        // HTTP routes. This test is the drift guard: it fails when a
        // route is added, removed, or re-methoded without the
        // document changing with it.
        let doc: serde_json::Value =
            serde_json::from_str(include_str!("../../../contract/world-openapi.v1.json"))
                .expect("world-openapi.v1.json parses");
        let paths = doc["paths"].as_object().expect("openapi paths object");

        // The expected inventory, mirroring world_http_routes() (the
        // socket route and the explore pages are out of the
        // document's stated scope).
        let expected: std::collections::BTreeMap<&str, &[&str]> = [
            ("/api/world/invite", &["post"][..]),
            ("/api/world/current-release", &["get"][..]),
            ("/api/world/current-release/module", &["get"][..]),
            ("/api/world/host-view", &["get"][..]),
            ("/api/world/metrics", &["get"][..]),
            ("/api/world/directory", &["get", "post"][..]),
            ("/id/session/{id}", &["delete", "post"][..]),
            ("/id/session/{id}/stream", &["get"][..]),
            ("/api/world/{world}/locks", &["get"][..]),
            ("/api/world/{world}/locks/{verb}", &["delete", "put"][..]),
            (
                "/api/world/{world}/locks/{verb}/test/{subject}",
                &["get"][..],
            ),
            (
                "/api/world/{world}/tags/{subject}/{tag}",
                &["delete", "put"][..],
            ),
        ]
        .into_iter()
        .collect();

        let documented: std::collections::BTreeSet<&str> =
            paths.keys().map(String::as_str).collect();
        let wanted: std::collections::BTreeSet<&str> = expected.keys().copied().collect();
        assert_eq!(
            documented, wanted,
            "openapi paths drifted from the route inventory"
        );
        for (path, methods) in &expected {
            let item = paths[*path].as_object().expect("path item object");
            let documented_methods: std::collections::BTreeSet<&str> =
                item.keys().map(String::as_str).collect();
            let wanted_methods: std::collections::BTreeSet<&str> =
                methods.iter().copied().collect();
            assert_eq!(
                documented_methods, wanted_methods,
                "openapi methods drifted for {path}"
            );
        }

        // Every route literal registered in this file under the
        // document's scope must be documented — this arm catches a
        // route added to world_http_routes() even when the table
        // above was not updated to match. The lock and tag routes
        // (#21488) live in world_locks.rs.
        for source in [include_str!("world_ws.rs"), include_str!("world_locks.rs")] {
            let mut rest = source;
            while let Some(at) = rest.find(".route(\"") {
                rest = &rest[at + ".route(\"".len()..];
                let end = rest.find('"').expect("route literal closes");
                let literal = &rest[..end];
                if literal.starts_with("/api/world") || literal.starts_with("/id/session") {
                    assert!(
                        paths.contains_key(literal),
                        "route {literal} is registered but missing from world-openapi.v1.json"
                    );
                }
                rest = &rest[end..];
            }
        }
    }
}
