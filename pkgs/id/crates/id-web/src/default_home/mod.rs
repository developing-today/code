//! Default `id` layout view (`id-default-home`) and unified multi-platform APIs.
//!
//! Provides the persistent host `SessionPool`, unified global stream API,
//! compat gateways (`/native`, `/embed`, `/compat/{gopher,gemini}`),
//! per-scope `#176` hash isolation, and multi-app viewer/protocol helper APIs.
//!
//! This module serves the 5-region responsive Default `id` Layout View on
//! `GET /` (non-partial requests) and `GET /default-home`:
//!
//! 1. **Top (`#region-qotd`)** — deterministic daily Quote of the Day banner.
//! 2. **Left (`#region-stream`)** — Global All-`id` Interactive Stream
//!    (`chat`, `forums`, `microblog`, `app_result`; plus legacy `phpbb`/`tweet`
//!    compat aliases) with XSS-safe rendering and a
//!    native `<form method="POST" action="/api/stream/post">` working both with
//!    and without JavaScript.
//! 3. **Center (`#region-center`)** — largest pane at XL (`>= 1280px`), combining
//!    the World/File Explorer and deterministic D5 polar radial graph SVG +
//!    semantic list/tree fallback.
//! 4. **Right (`#region-discover`)** — merged Recent Documents, Provenance
//!    Recommendations, Tags, and Live Activity; collapses into a toggleable
//!    drawer at LG (`1024..1279px`).
//! 5. **Bottom (`#region-apps`)** — open app tabs, `[+ Launch App]`,
//!    `[Background (N)]`, and a contained `<roc-wasm-app id="child-embed-pane">`
//!    with mandatory `<noscript>` semantic fallback.

mod compute;
mod graph;
mod protocols;
mod stream_ui;
mod stream_ui_graph;
mod surface;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use axum::{Json, Router, http::StatusCode};
use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use id_core::layout::{EmbedMode, Rect, SessionDescriptor, SessionStatus};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use super::AppState;

pub(crate) use protocols::is_safe_viewer_url;
pub use protocols::parse_d1_uri;
pub use stream_ui::{
    DefaultHomeQuery, default_home_page_handler, normalize_default_view, render_default_home_html,
    render_default_home_html_with_doc, render_default_home_html_with_graph,
};
pub use surface::{NativeAppExecutor, NativeAppView};

use surface::CreateSessionRequest;

/// Valid mobile/single-region page identifiers for the Default `id` Layout View.
pub const VALID_DEFAULT_VIEWS: &[&str] = &["explore_graph", "stream", "discover", "apps", "qotd"];

const STREAM_BROADCAST_CAPACITY: usize = 64;
const D5_DRAWN_VERBS: &[&str] = &["reply", "quote", "embed", "mention", "attach", "nest"];
const MAX_CLIENT_SESSION_NUM: u64 = 1_000_000_000;

fn parse_prefixed_u64(id: &str, prefix: &str) -> Option<u64> {
    let rest = id.strip_prefix(prefix)?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<u64>().ok()
}

pub use id_store::default_home_store::{
    DEFAULT_HOME_STORE_FILE_NAME, DefaultHomeSnapshot, DefaultHomeStore, DefaultHomeStoreError,
    QotdQuote, RecommendationEdge, ScopedHashRecord, StreamEntry,
};

#[derive(Debug)]
enum TofuCheckResult {
    FirstUse,
    Matched,
    Mismatch { expected: String },
}

/// Shared mutable state for the Default `id` Layout View and unified APIs.
pub struct DefaultHomeState {
    qotd_quotes: RwLock<Vec<QotdQuote>>,
    stream_entries: RwLock<Vec<StreamEntry>>,
    next_stream_id: AtomicU64,
    stream_tx: broadcast::Sender<StreamEntry>,
    sessions: RwLock<Vec<SessionDescriptor>>,
    next_session_num: AtomicU64,
    scoped_hashes: RwLock<BTreeMap<String, BTreeMap<String, ScopedHashRecord>>>,
    carrier_signing_key: SigningKey,
    tofu_pins: RwLock<BTreeMap<String, String>>,
    revoked_caps: RwLock<BTreeSet<String>>,
    recommendation_edges: RwLock<Vec<RecommendationEdge>>,
    next_reco_version: AtomicU64,
    ssh_expected_fp: RwLock<Option<String>>,
    ssh_expected_fp_explicit: bool,
    scoped_fs_root: Option<PathBuf>,
    native_apps: RwLock<Option<Arc<dyn NativeAppExecutor>>>,
    persistence: Option<Arc<DefaultHomeStore>>,
    write_lock: tokio::sync::Mutex<()>,
    d5_graph: RwLock<graph::D5Dataset>,
    routes_state: crate::default_home_routes::DefaultHomeRoutesState,
}

impl std::fmt::Debug for DefaultHomeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let stream_len = self
            .stream_entries
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        let session_len = self
            .sessions
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        f.debug_struct("DefaultHomeState")
            .field("stream_entries", &stream_len)
            .field("sessions", &session_len)
            .field("scoped_fs_root", &self.scoped_fs_root)
            .field("persistent", &self.persistence.is_some())
            .finish_non_exhaustive()
    }
}

impl Default for DefaultHomeState {
    fn default() -> Self {
        Self::new()
    }
}

impl DefaultHomeState {
    fn default_seed_snapshot() -> DefaultHomeSnapshot {
        let qotd_quotes = vec![
            QotdQuote {
                id: "q-1".to_owned(),
                author: "Edsger Dijkstra".to_owned(),
                text: "Simplicity is prerequisite for reliability.".to_owned(),
            },
            QotdQuote {
                id: "q-2".to_owned(),
                author: "Barbara Liskov".to_owned(),
                text: "Abstraction is the key to managing software complexity.".to_owned(),
            },
            QotdQuote {
                id: "q-3".to_owned(),
                author: "Leslie Lamport".to_owned(),
                text: "A distributed system is one in which the failure of a computer you did not know existed can render your own computer unusable.".to_owned(),
            },
            QotdQuote {
                id: "q-4".to_owned(),
                author: "Donald Knuth".to_owned(),
                text: "Programs are meant to be read by humans and only incidentally for computers to execute.".to_owned(),
            },
        ];

        let stream_entries = vec![
            StreamEntry {
                id: "st-1".to_owned(),
                kind: "chat".to_owned(),
                author: "alice".to_owned(),
                body: "Welcome to the unified ID stream!".to_owned(),
                reply_to: None,
                app_id: None,
                result_kind: None,
                outcome: None,
                app_result: None,
            },
            StreamEntry {
                id: "st-2".to_owned(),
                kind: "forums".to_owned(),
                author: "bob".to_owned(),
                body: "Thread: Architecture notes for default view.".to_owned(),
                reply_to: None,
                app_id: None,
                result_kind: None,
                outcome: None,
                app_result: None,
            },
            StreamEntry {
                id: "st-3".to_owned(),
                kind: "microblog".to_owned(),
                author: "carol".to_owned(),
                body: "Deterministic polar radial graphs shipped!".to_owned(),
                reply_to: None,
                app_id: None,
                result_kind: None,
                outcome: None,
                app_result: None,
            },
            StreamEntry {
                id: "st-4".to_owned(),
                kind: "app_result".to_owned(),
                author: "dave".to_owned(),
                body: "dave defeated bob in 28 moves.".to_owned(),
                reply_to: None,
                app_id: Some("chess".to_owned()),
                result_kind: Some("match".to_owned()),
                outcome: Some("1-0".to_owned()),
                app_result: None,
            },
        ];

        let sessions = vec![SessionDescriptor {
            session_id: "sess-initial-1".to_owned(),
            app_id: "docs-viewer".to_owned(),
            slot_id: Some("slot-1".to_owned()),
            page_id: "workspace".to_owned(),
            status: SessionStatus::Foreground,
            mode: EmbedMode::Embed,
            rect: Rect::new(0, 0, 720, 640),
            focused: true,
            is_pure: true,
            tick_count: 1,
            last_active_at: 1,
            escalated: false,
        }];

        DefaultHomeSnapshot {
            qotd_quotes,
            stream_entries,
            next_stream_id: 5,
            sessions,
            next_session_num: 2,
            scoped_hashes: BTreeMap::new(),
            carrier_signing_key_bytes: SigningKey::generate(&mut rand::rng()).to_bytes(),
            tofu_pins: BTreeMap::new(),
            revoked_caps: BTreeSet::new(),
            recommendation_edges: Vec::new(),
            route_states: BTreeMap::new(),
            journal_seq: 0,
            journal_head_hash: [0u8; 32],
        }
    }

    fn from_snapshot(
        mut snapshot: DefaultHomeSnapshot,
        persistence: Option<Arc<DefaultHomeStore>>,
    ) -> Self {
        let (stream_tx, _) = broadcast::channel(STREAM_BROADCAST_CAPACITY);
        let scoped_fs_root = std::env::var_os("ID_SCOPED_FS_ROOT").map(PathBuf::from);
        let env_ssh_fp = std::env::var("ID_SSH_EXPECTED_FP")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        let ssh_expected_fp_explicit = env_ssh_fp.is_some();
        if let Ok(raw_pins) = std::env::var("ID_GEMINI_TOFU_PINS") {
            for entry in raw_pins.split([',', ';']) {
                let trimmed = entry.trim();
                if let Some((host_port, fp)) = trimmed.split_once('=') {
                    let hp = host_port.trim();
                    let f = fp.trim();
                    if !hp.is_empty() && !f.is_empty() {
                        snapshot.tofu_pins.insert(hp.to_owned(), f.to_owned());
                    }
                }
            }
        }
        let carrier_signing_key = snapshot.carrier_signing_key();
        let next_reco_version = snapshot
            .recommendation_edges
            .iter()
            .map(|e| e.version)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let d5_graph = snapshot
            .route_states
            .get(crate::default_home_routes::NS_D5_GRAPH)
            .and_then(
                |bytes| match serde_json::from_slice::<graph::D5Dataset>(bytes) {
                    Ok(ds) => Some(ds),
                    Err(err) => {
                        tracing::warn!(
                            namespace = crate::default_home_routes::NS_D5_GRAPH,
                            error = %err,
                            "d5_graph snapshot schema mismatch; falling back to empty default"
                        );
                        None
                    }
                },
            )
            .unwrap_or_default();
        let routes_state = crate::default_home_routes::DefaultHomeRoutesState::from_persisted_map(
            &snapshot.route_states,
        );

        Self {
            qotd_quotes: RwLock::new(snapshot.qotd_quotes),
            stream_entries: RwLock::new(snapshot.stream_entries),
            next_stream_id: AtomicU64::new(snapshot.next_stream_id),
            stream_tx,
            sessions: RwLock::new(snapshot.sessions),
            next_session_num: AtomicU64::new(snapshot.next_session_num),
            scoped_hashes: RwLock::new(snapshot.scoped_hashes),
            carrier_signing_key,
            tofu_pins: RwLock::new(snapshot.tofu_pins),
            revoked_caps: RwLock::new(snapshot.revoked_caps),
            recommendation_edges: RwLock::new(snapshot.recommendation_edges),
            next_reco_version: AtomicU64::new(next_reco_version),
            ssh_expected_fp: RwLock::new(env_ssh_fp),
            ssh_expected_fp_explicit,
            scoped_fs_root,
            native_apps: RwLock::new(None),
            persistence,
            write_lock: tokio::sync::Mutex::new(()),
            d5_graph: RwLock::new(d5_graph),
            routes_state,
        }
    }

    /// Construct a fresh ephemeral [`DefaultHomeState`] populated with
    /// deterministic initial QOTD, stream, session, and security-gate fixtures.
    pub fn new() -> Self {
        Self::from_snapshot(Self::default_seed_snapshot(), None)
    }

    /// Construct an in-memory [`DefaultHomeState`] backed by an ephemeral
    /// [`DefaultHomeStore::in_memory`] database and optional untagged
    /// `iroh_blobs` mirror (creating zero files on disk).
    pub fn in_memory(blob_store: Option<iroh_blobs::api::Store>) -> anyhow::Result<Self> {
        let store = DefaultHomeStore::in_memory(blob_store)?;
        let snapshot = store.load_or_seed(Self::default_seed_snapshot())?;
        Ok(Self::from_snapshot(snapshot, Some(Arc::new(store))))
    }

    /// Open (or crash-safely create and seed) a durable [`DefaultHomeState`]
    /// backed by `.default-home.redb` at `db_path` and optional untagged
    /// `iroh_blobs` content-addressed mirroring.
    pub async fn open(
        db_path: PathBuf,
        blob_store: Option<iroh_blobs::api::Store>,
    ) -> anyhow::Result<Self> {
        let seed = Self::default_seed_snapshot();
        let (store, snapshot) =
            tokio::task::spawn_blocking(move || -> Result<_, DefaultHomeStoreError> {
                let store = DefaultHomeStore::open(&db_path, blob_store)?;
                let snapshot = store.load_or_seed(seed)?;
                Ok((store, snapshot))
            })
            .await
            .map_err(|err| anyhow::anyhow!("default home store open task failed: {err}"))??;
        Ok(Self::from_snapshot(snapshot, Some(Arc::new(store))))
    }

    /// Return the underlying durable [`DefaultHomeStore`], if attached.
    pub const fn store(&self) -> Option<&Arc<DefaultHomeStore>> {
        self.persistence.as_ref()
    }

    /// Construct a [`DefaultHomeState`] pinned to a specific scoped filesystem root.
    #[must_use]
    pub fn with_scoped_fs_root(mut self, root: PathBuf) -> Self {
        self.scoped_fs_root = Some(root);
        self
    }

    /// Resolve a hash strictly within a single isolation scope (`#176`).
    pub fn resolve_scoped_hash(&self, scope: &str, hash: &str) -> Option<ScopedHashRecord> {
        let scopes = self
            .scoped_hashes
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        scopes.get(scope).and_then(|map| map.get(hash)).cloned()
    }

    /// Pin a Gemini TOFU fingerprint for `host:port`, persisting durably when a
    /// [`DefaultHomeStore`] is attached.
    pub fn pin_tofu(&self, host: &str, port: u16, fingerprint: String) {
        let key = format!("{host}:{port}");
        if let Some(store) = &self.persistence
            && let Err(err) = store.pin_tofu(&key, &fingerprint)
        {
            tracing::error!(error = %err, host_port = %key, "failed to persist TOFU pin");
            return;
        }
        let mut pins = self
            .tofu_pins
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        pins.insert(key, fingerprint);
    }

    /// Seed an in-memory Gemini TOFU fingerprint for `host:port` when no pin
    /// already exists (for example, from a co-located `id serve --gemini-port`
    /// listener).
    ///
    /// Unlike [`Self::pin_tofu`], this intentionally does **not** append to the
    /// durable `.default-home.redb` journal so ephemeral self-signed listener
    /// certificates never pollute persisted state across restarts, and any
    /// previously persisted or `ID_GEMINI_TOFU_PINS`-configured pin takes
    /// precedence.
    pub fn seed_tofu_pin_if_absent(&self, host: &str, port: u16, fingerprint: &str) {
        let host = host.trim();
        let fp = fingerprint.trim();
        if host.is_empty() || fp.is_empty() {
            return;
        }
        let key = format!("{host}:{port}");
        let mut pins = self
            .tofu_pins
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        pins.entry(key).or_insert_with(|| fp.to_owned());
    }

    /// Set the default expected SSH host-key fingerprint (for example, from a
    /// co-located `id serve --world-ssh-port` listener) unless an explicit
    /// `ID_SSH_EXPECTED_FP` environment override was configured at startup.
    pub fn set_default_ssh_expected_fp(&self, fingerprint: &str) {
        if self.ssh_expected_fp_explicit {
            return;
        }
        let fp = fingerprint.trim();
        if fp.is_empty() {
            return;
        }
        let mut guard = self
            .ssh_expected_fp
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *guard = Some(fp.to_owned());
    }

    /// Attach a host [`NativeAppExecutor`] backing `/native/{app}`, `/embed/{app}`,
    /// and `/compat/{gopher,gemini}/{app}/*`.
    pub fn set_native_app_executor(&self, executor: Arc<dyn NativeAppExecutor>) {
        *self
            .native_apps
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(executor);
    }

    pub(super) fn native_app_executor(&self) -> Option<Arc<dyn NativeAppExecutor>> {
        self.native_apps
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(Arc::clone)
    }

    /// Durably revoke a capability reference checked during transport dispatch.
    pub async fn revoke_cap(&self, cap_ref: String) -> Result<(), DefaultHomeStoreError> {
        let _guard = self.write_lock.lock().await;
        if let Some(store) = &self.persistence {
            let store_handle = Arc::clone(store);
            let cap_for_db = cap_ref.clone();
            tokio::task::spawn_blocking(move || store_handle.revoke_cap(&cap_for_db))
                .await
                .map_err(map_join_err)??;
        }
        let mut revoked = self
            .revoked_caps
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        revoked.insert(cap_ref);
        Ok(())
    }

    async fn submit_qotd(
        &self,
        author: String,
        text: String,
    ) -> Result<QotdQuote, DefaultHomeStoreError> {
        let _guard = self.write_lock.lock().await;
        let quote = if let Some(store) = &self.persistence {
            let store_handle = Arc::clone(store);
            tokio::task::spawn_blocking(move || store_handle.add_qotd(author, text))
                .await
                .map_err(map_join_err)??
        } else {
            let len = self
                .qotd_quotes
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .len();
            QotdQuote {
                id: format!("q-{}", len + 1),
                author,
                text,
            }
        };
        self.qotd_quotes
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push(quote.clone());
        Ok(quote)
    }

    async fn append_stream_entry_persisted(
        &self,
        make_entry: impl FnOnce(String) -> StreamEntry + Send + 'static,
    ) -> Result<StreamEntry, DefaultHomeStoreError> {
        let _guard = self.write_lock.lock().await;
        let entry = if let Some(store) = &self.persistence {
            let store_handle = Arc::clone(store);
            let committed =
                tokio::task::spawn_blocking(move || store_handle.append_stream_entry(make_entry))
                    .await
                    .map_err(map_join_err)??;
            if let Some(num) = parse_prefixed_u64(&committed.id, "st-")
                && let Some(next_id) = num.checked_add(1)
            {
                self.next_stream_id.fetch_max(next_id, Ordering::Relaxed);
            }
            if let Ok(entry_bytes) = serde_json::to_vec(&committed)
                && let Err(err) = store.mirror_blob_to_iroh(entry_bytes).await
            {
                tracing::warn!(
                    error = %err,
                    entry_id = %committed.id,
                    "failed to mirror committed stream entry blob to iroh_blobs"
                );
            }
            committed
        } else {
            let current = self.next_stream_id.load(Ordering::Relaxed);
            let suggested = format!("st-{current}");
            let created = make_entry(suggested.clone());
            let mut new_next = if created.id == suggested {
                current
                    .checked_add(1)
                    .ok_or(DefaultHomeStoreError::CorruptMeta(
                        "next_stream_id overflow",
                    ))?
            } else {
                current
            };
            if let Some(num) = parse_prefixed_u64(&created.id, "st-") {
                let floor = num
                    .checked_add(1)
                    .ok_or(DefaultHomeStoreError::CorruptMeta(
                        "next_stream_id overflow",
                    ))?;
                new_next = new_next.max(floor);
            }
            self.next_stream_id.store(new_next, Ordering::Relaxed);
            created
        };

        {
            let mut entries = self
                .stream_entries
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            entries.push(entry.clone());
        }
        let _ = self.stream_tx.send(entry.clone());
        Ok(entry)
    }

    async fn create_or_upsert_session(
        &self,
        req: CreateSessionRequest,
    ) -> Result<(SessionDescriptor, usize), DefaultHomeStoreError> {
        let _guard = self.write_lock.lock().await;
        let mode = match req.mode.as_deref() {
            Some("integrate") => EmbedMode::Integrate,
            _ => EmbedMode::Embed,
        };
        let status = match req.status.as_deref() {
            Some("background") => SessionStatus::Background,
            Some("detached") => SessionStatus::Detached,
            Some("destroyed") => SessionStatus::Destroyed,
            Some("faulted") => SessionStatus::Faulted,
            _ => SessionStatus::Foreground,
        };
        let custom_session_id = req
            .session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let app_id = req.app_id.unwrap_or_else(|| "default-view".to_owned());
        let slot_id = req.slot_id;
        let page_id = req.page_id.unwrap_or_else(|| "workspace".to_owned());
        let is_pure =
            crate::default_home_routes::layout_caps::app_capability_profile(&app_id).is_pure();
        let existing_prev = custom_session_id.as_deref().and_then(|cid| {
            self.sessions
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .find(|s| s.session_id == cid)
                .cloned()
        });
        let rect = Rect::new(
            req.x
                .unwrap_or_else(|| existing_prev.as_ref().map_or(0, |p| p.rect.x)),
            req.y
                .unwrap_or_else(|| existing_prev.as_ref().map_or(0, |p| p.rect.y)),
            req.width
                .unwrap_or_else(|| existing_prev.as_ref().map_or(480, |p| p.rect.width)),
            req.height
                .unwrap_or_else(|| existing_prev.as_ref().map_or(360, |p| p.rect.height)),
        );
        let focused = req
            .focused
            .unwrap_or_else(|| existing_prev.as_ref().is_some_and(|p| p.focused));
        let escalated = req
            .escalated
            .unwrap_or_else(|| existing_prev.as_ref().is_some_and(|p| p.escalated));
        let tick_count = existing_prev.as_ref().map_or(1, |p| p.tick_count.max(1));
        let now_ms = crate::default_home_routes::apps_common::unix_now_ms();

        let make_session = move |num: u64| SessionDescriptor {
            session_id: custom_session_id.unwrap_or_else(|| format!("sess-live-{num}")),
            app_id,
            slot_id: Some(slot_id.unwrap_or_else(|| format!("slot-{num}"))),
            page_id,
            status,
            mode,
            rect,
            focused,
            is_pure,
            tick_count,
            last_active_at: now_ms.max(num),
            escalated,
        };

        let desc = if let Some(store) = &self.persistence {
            let store_handle = Arc::clone(store);
            let (committed, _count) =
                tokio::task::spawn_blocking(move || store_handle.upsert_session(make_session))
                    .await
                    .map_err(map_join_err)??;
            if let Some(num) = parse_prefixed_u64(&committed.session_id, "sess-live-")
                && let Some(next_num) = num.checked_add(1)
            {
                self.next_session_num.fetch_max(next_num, Ordering::Relaxed);
            }
            committed
        } else {
            let current = self.next_session_num.load(Ordering::Relaxed);
            let suggested_id = format!("sess-live-{current}");
            let created = make_session(current);
            let mut new_next = if created.session_id == suggested_id {
                current
                    .checked_add(1)
                    .ok_or(DefaultHomeStoreError::CorruptMeta(
                        "next_session_num overflow",
                    ))?
            } else {
                current
            };
            if let Some(k) = parse_prefixed_u64(&created.session_id, "sess-live-") {
                let floor = k.checked_add(1).ok_or(DefaultHomeStoreError::CorruptMeta(
                    "next_session_num overflow",
                ))?;
                new_next = new_next.max(floor);
            }
            self.next_session_num.store(new_next, Ordering::Relaxed);
            created
        };

        let mut sessions = self
            .sessions
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = sessions
            .iter_mut()
            .find(|s| s.session_id == desc.session_id)
        {
            *existing = desc.clone();
        } else {
            sessions.push(desc.clone());
        }
        let count = sessions.len();
        Ok((desc, count))
    }

    /// Snapshot all host `SessionPool` descriptors (single source of truth).
    pub(crate) fn snapshot_sessions(&self) -> Vec<SessionDescriptor> {
        self.sessions
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Advance live `tick_count` and `last_active_at` on non-faulted, non-destroyed host
    /// sessions (persisting via [`DefaultHomeStore`] when configured) and return
    /// the updated snapshot.
    pub(crate) async fn tick_active_sessions(
        &self,
    ) -> Result<Vec<SessionDescriptor>, DefaultHomeStoreError> {
        let _guard = self.write_lock.lock().await;
        let now_ms = crate::default_home_routes::apps_common::unix_now_ms();
        let mut updated: Vec<SessionDescriptor> = {
            let sessions = self.sessions.read().unwrap_or_else(PoisonError::into_inner);
            sessions.clone()
        };

        for sess in &mut updated {
            if !matches!(
                sess.status,
                SessionStatus::Destroyed | SessionStatus::Faulted
            ) {
                sess.tick_count = sess.tick_count.saturating_add(1);
                sess.last_active_at = now_ms.max(sess.last_active_at.saturating_add(1));
            }
        }

        if let Some(store) = &self.persistence {
            let to_persist: Vec<SessionDescriptor> = updated
                .iter()
                .filter(|s| !matches!(s.status, SessionStatus::Destroyed | SessionStatus::Faulted))
                .cloned()
                .collect();
            let store_handle = Arc::clone(store);
            tokio::task::spawn_blocking(move || -> Result<(), DefaultHomeStoreError> {
                for desc in to_persist {
                    store_handle.upsert_session(move |_| desc)?;
                }
                Ok(())
            })
            .await
            .map_err(map_join_err)??;
        }

        {
            let mut sessions = self
                .sessions
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            sessions.clone_from(&updated);
        }
        Ok(updated)
    }

    async fn put_scoped_hash(
        &self,
        scope: String,
        alias: String,
        content: String,
    ) -> Result<(String, ScopedHashRecord), DefaultHomeStoreError> {
        let _guard = self.write_lock.lock().await;
        let (hash, record) = if let Some(store) = &self.persistence {
            store
                .mirror_blob_to_iroh(content.as_bytes().to_vec())
                .await?;
            let store_handle = Arc::clone(store);
            let scope_db = scope.clone();
            let alias_db = alias.clone();
            let content_db = content.clone();
            tokio::task::spawn_blocking(move || {
                store_handle.put_scoped_hash(&scope_db, &alias_db, &content_db)
            })
            .await
            .map_err(map_join_err)??
        } else {
            let hash = blake3_hex(content.as_bytes());
            let record = ScopedHashRecord {
                scope_id: scope.clone(),
                alias,
                content,
            };
            (hash, record)
        };

        let mut scopes = self
            .scoped_hashes
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let scope_map = scopes.entry(scope).or_default();
        scope_map.retain(|existing_hash, existing_rec| {
            existing_hash == &hash || existing_rec.alias != record.alias
        });
        scope_map.insert(hash.clone(), record.clone());
        Ok((hash, record))
    }

    async fn verify_or_pin_tofu(
        &self,
        host: &str,
        port: u16,
        fp: &str,
    ) -> Result<TofuCheckResult, DefaultHomeStoreError> {
        let _guard = self.write_lock.lock().await;
        let key = format!("{host}:{port}");
        {
            let pins = self
                .tofu_pins
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(pinned) = pins.get(&key) {
                if pinned != fp {
                    return Ok(TofuCheckResult::Mismatch {
                        expected: pinned.clone(),
                    });
                }
                return Ok(TofuCheckResult::Matched);
            }
        }
        if let Some(store) = &self.persistence {
            let store_handle = Arc::clone(store);
            let key_db = key.clone();
            let fp_db = fp.to_owned();
            tokio::task::spawn_blocking(move || store_handle.pin_tofu(&key_db, &fp_db))
                .await
                .map_err(map_join_err)??;
        }
        self.tofu_pins
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, fp.to_owned());
        Ok(TofuCheckResult::FirstUse)
    }

    fn snapshot_stream(&self) -> Vec<StreamEntry> {
        self.stream_entries
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(super) fn snapshot_recommendation_edges(&self) -> Vec<RecommendationEdge> {
        self.recommendation_edges
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(super) async fn add_recommendation_edge_persisted(
        &self,
        make_edge: impl FnOnce(u64) -> RecommendationEdge + Send + 'static,
    ) -> Result<RecommendationEdge, DefaultHomeStoreError> {
        let _guard = self.write_lock.lock().await;
        let edge = if let Some(store) = &self.persistence {
            let store_handle = Arc::clone(store);
            let committed = tokio::task::spawn_blocking(move || {
                store_handle.add_recommendation_edge(make_edge)
            })
            .await
            .map_err(map_join_err)??;
            if let Some(next_ver) = committed.version.checked_add(1) {
                self.next_reco_version
                    .fetch_max(next_ver, Ordering::Relaxed);
            }
            committed
        } else {
            let version = self.next_reco_version.fetch_add(1, Ordering::Relaxed);
            let mut created = make_edge(version);
            created.version = version;
            created
        };
        self.recommendation_edges
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push(edge.clone());
        Ok(edge)
    }

    fn carrier_pub_hex(&self) -> String {
        hex_encode_bytes(self.carrier_signing_key.verifying_key().as_bytes())
    }

    /// Borrow the persisted Ed25519 carrier signing key for sibling route modules.
    pub(crate) const fn carrier_signing_key(&self) -> &SigningKey {
        &self.carrier_signing_key
    }

    /// Check whether `cap_ref` has been revoked.
    pub(crate) fn is_cap_revoked(&self, cap_ref: &str) -> bool {
        self.revoked_caps
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(cap_ref)
    }

    /// Borrow the modular sub-route state container.
    pub(crate) const fn routes_state(&self) -> &crate::default_home_routes::DefaultHomeRoutesState {
        &self.routes_state
    }

    fn snapshot_d5_graph(&self) -> graph::D5Dataset {
        self.d5_graph
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn upsert_d5_graph(
        &self,
        objects: Vec<graph::D5Object>,
        links: Vec<graph::D5Link>,
        replace: bool,
    ) -> Result<(usize, usize), &'static str> {
        let mut guard = self
            .d5_graph
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        guard.apply_upsert(objects, links, replace)
    }

    /// Persist a single modular route-state namespace (or `d5_graph`) atomically
    /// into `dh_route_state_v1`, strictly serialized via `self.write_lock`.
    ///
    /// Callers MUST drop any `std::sync::RwLock` guard before awaiting this method.
    #[allow(clippy::result_large_err)]
    pub(crate) async fn persist_route_namespace(
        &self,
        namespace: &'static str,
    ) -> Result<(), axum::response::Response> {
        let Some(store) = &self.persistence else {
            return Ok(());
        };
        let _guard = self.write_lock.lock().await;
        let bytes = if namespace == crate::default_home_routes::NS_D5_GRAPH {
            let snap = self.snapshot_d5_graph();
            serde_json::to_vec(&snap)
        } else {
            self.routes_state.snapshot_namespace_bytes(namespace)
        }
        .map_err(|err| {
            tracing::error!(
                namespace,
                error = %err,
                "failed to serialize route state namespace"
            );
            crate::default_home_routes::apps_common::json_nosniff(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "ok": false, "error": "persistence_failed" }),
            )
        })?;
        let store_handle = Arc::clone(store);
        let save_res =
            tokio::task::spawn_blocking(move || store_handle.save_route_state(namespace, &bytes))
                .await
                .map_err(map_join_err);
        let save_err = match save_res {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(err)) | Err(err) => err,
        };
        tracing::error!(
            namespace,
            error = %save_err,
            "failed to persist route state namespace"
        );
        Err(crate::default_home_routes::apps_common::json_nosniff(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "ok": false, "error": "persistence_failed" }),
        ))
    }
}

fn map_join_err(err: tokio::task::JoinError) -> DefaultHomeStoreError {
    DefaultHomeStoreError::Io(std::io::Error::other(err))
}

fn persistence_error_response(err: &DefaultHomeStoreError) -> (StatusCode, Json<Value>) {
    tracing::error!(error = %err, "default home persistence failed");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "ok": false, "error": "persistence_failed" })),
    )
}

pub(crate) fn escape_json_for_script(raw: &str) -> String {
    raw.replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

/// Build the Axum route tree for the Default `id` Layout View, host `SessionPool`,
/// global stream API, compat gateways, `#176` scoped store, and viewer/protocol APIs.
pub fn default_home_routes() -> Router<AppState> {
    Router::new()
        .merge(stream_ui::router())
        .merge(graph::router())
        .merge(surface::router())
        .merge(compute::router())
        .merge(protocols::router())
        .merge(crate::default_home_routes::router())
}

// =============================================================================
// Shared Crypto, Hex & Text Utilities
// =============================================================================

fn blake3_bytes(data: &[u8]) -> [u8; 32] {
    *iroh_blobs::Hash::new(data).as_bytes()
}

pub(crate) fn blake3_hex(data: &[u8]) -> String {
    iroh_blobs::Hash::new(data).to_string()
}

fn hex_encode_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn hex_decode_bytes(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let pair = std::str::from_utf8(&bytes[i..i + 2]).ok()?;
        let val = u8::from_str_radix(pair, 16).ok()?;
        out.push(val);
        i += 2;
    }
    Some(out)
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn verify_ed25519_hex(pub_hex: &str, sig_hex: &str, msg: &[u8]) -> bool {
    let Some(pub_bytes) = hex_decode_bytes(pub_hex) else {
        return false;
    };
    let Some(sig_bytes) = hex_decode_bytes(sig_hex) else {
        return false;
    };
    let Ok(pub_arr) = <[u8; 32]>::try_from(pub_bytes.as_slice()) else {
        return false;
    };
    let Ok(sig_arr) = <[u8; 64]>::try_from(sig_bytes.as_slice()) else {
        return false;
    };
    let Ok(vk) = VerifyingKey::from_bytes(&pub_arr) else {
        return false;
    };
    let sig = Signature::from_bytes(&sig_arr);
    vk.verify_strict(msg, &sig).is_ok()
}

fn truncate_ellipsis(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars == 0 {
        return text.to_owned();
    }
    let prefix: String = text.chars().take(max_chars - 1).collect();
    format!("{prefix}…")
}

// =============================================================================
// Unit & Integration Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{AppState, WebSecurity, create_router};
    use axum::body::{Body, to_bytes};
    use axum::http::{HeaderMap, Request, header};
    use iroh_blobs::store::mem::MemStore;
    use std::path::Path as FsPath;
    use tower::ServiceExt as _;

    async fn test_app_state() -> (AppState, tempfile::TempDir) {
        let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(iroh::RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let store: iroh_blobs::api::Store = MemStore::new().into();
        let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
        let docs = iroh_docs::protocol::Docs::memory()
            .spawn(endpoint, store.clone(), gossip)
            .await
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let tag_store = Arc::new(
            id_store::tags::TagStore::init_in(&docs, "default-home-test", dir.path().join("meta"))
                .await
                .unwrap(),
        );
        let state = AppState::new(
            store,
            None,
            "test-node".to_owned(),
            tag_store,
            [9u8; 32],
            dir.path().join("identities.redb"),
        )
        .await
        .unwrap();
        (state, dir)
    }

    async fn send_req(router: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
        let resp = router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = to_bytes(resp.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap()
            .to_vec();
        (status, headers, bytes)
    }

    // Oracle: a fault keeps its slot and last tick, survives serialization
    // and cannot gain a runnable module by visiting the home page again.
    #[tokio::test]
    async fn faulted_session_retains_its_slot_without_remounting_or_ticking() {
        let (state, _dir) = test_app_state().await;
        let (original, _) = state
            .default_home
            .create_or_upsert_session(CreateSessionRequest {
                session_id: Some("sess-fault".to_owned()),
                status: Some("faulted".to_owned()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(original.status, SessionStatus::Faulted);
        let html = render_default_home_html(&state.default_home, "explore_graph", false);
        let payload = html
            .split_once("const initialSessionsPayload = ")
            .unwrap()
            .1;
        let pool: Value =
            serde_json::from_str(payload.split_once(";\nconst activeDocId").unwrap().0).unwrap();
        let session = pool["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["session_id"] == "sess-fault")
            .unwrap();
        assert_eq!(session["status"], "faulted");
        assert_eq!(session["tick_count"], original.tick_count);
        assert_eq!(session["wasm_src"], Value::Null);
        let router = create_router(state, WebSecurity::default());
        let (status, _, body) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/layout/workspace")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"preset":"id_default_home"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let result: Value = serde_json::from_slice(&body).unwrap();
        let saved = result["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["session_id"] == "sess-fault")
            .unwrap();
        assert_eq!(saved["state"], "faulted");
        assert_eq!(saved["ticks"], original.tick_count);
        assert_eq!(saved["slot_id"], json!(original.slot_id));
    }

    #[tokio::test]
    async fn default_home_renders_five_regions_zero_js_and_xss_safe_stream() {
        let (state, _dir) = test_app_state().await;
        let router = create_router(state, WebSecurity::default());

        // 1. Default view renders all 5 regions + embed pane
        let (status, _, bytes) = send_req(
            &router,
            Request::builder().uri("/").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let html = String::from_utf8(bytes).unwrap();
        for id in [
            "id=\"region-qotd\"",
            "id=\"region-stream\"",
            "id=\"region-center\"",
            "id=\"region-discover\"",
            "id=\"region-apps\"",
            "id=\"btn-launch-app\"",
            "id=\"bg-count\"",
            "id=\"child-embed-pane\"",
            "mode=\"embed\"",
            "<noscript>",
            "/static/roc-web-wasm/embed.mjs",
            "defaultSessionPool",
            "window.__idWasmHost",
        ] {
            assert!(html.contains(id), "missing {id}");
        }
        assert!(!html.contains("data-world-program"));

        // 2. Zero-JS mode emits zero <script>, zero .wasm, zero <roc-wasm-app>, zero <canvas>
        let (status, _, bytes) = send_req(
            &router,
            Request::builder()
                .uri("/?mode=zero-js&view=bogus")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let nojs = String::from_utf8(bytes).unwrap();
        assert!(nojs.contains("data-active-page=\"explore_graph\""));
        assert!(!nojs.contains("<script"));
        assert!(!nojs.contains("<roc-wasm-app"));
        assert!(!nojs.contains(".wasm"));
        assert!(!nojs.contains("<canvas"));

        // 3. Stream XSS payload is strictly escaped and native form POST redirects 303
        let (status, _, _) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/stream/post")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json")
                .body(Body::from(
                    r#"{"kind":"chat","author":"mallory","body":"<script>window.__xss=1</script>xss-marker"}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);

        let (status, headers, _) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/stream/post")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "kind=chat&author=tester&replyTo=st-1&body=hello+zerojs",
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(headers.get(header::LOCATION).unwrap(), "/?view=stream");

        let (_, _, bytes) = send_req(
            &router,
            Request::builder().uri("/").body(Body::empty()).unwrap(),
        )
        .await;
        let updated = String::from_utf8(bytes).unwrap();
        assert!(!updated.contains("<script>window.__xss=1</script>"));
        assert!(updated.contains("&lt;script&gt;window.__xss=1&lt;/script&gt;xss-marker"));
        assert!(updated.contains("in reply to st-1"));
        assert!(updated.contains("hello zerojs"));
    }

    #[tokio::test]
    async fn scoped_hash_store_prevents_issue_176_collision() {
        let (state, _dir) = test_app_state().await;
        let router = create_router(state, WebSecurity::default());

        let payload = r#"{"alias":"alt-text-test-doc.md","content":"Identical #176 payload"}"#;
        let (s1, _, b1) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/scope/alt-text-test/store")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await;
        assert_eq!(s1, StatusCode::CREATED);
        let j1: Value = serde_json::from_slice(&b1).unwrap();

        let payload2 = r#"{"alias":"redirect-test-doc.md","content":"Identical #176 payload"}"#;
        let (s2, _, b2) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/scope/redirect-test/store")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(payload2))
                .unwrap(),
        )
        .await;
        assert_eq!(s2, StatusCode::CREATED);
        let j2: Value = serde_json::from_slice(&b2).unwrap();
        assert_eq!(j1["hash"], j2["hash"]);

        let redir_url = j2["redirectUrl"].as_str().unwrap();
        let (s3, h3, _) = send_req(
            &router,
            Request::builder()
                .uri(redir_url)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s3, StatusCode::FOUND);
        let loc = h3.get(header::LOCATION).unwrap().to_str().unwrap();
        assert!(loc.contains("redirect-test-doc.md"));
        assert!(!loc.contains("alt-text-test"));
    }

    #[tokio::test]
    async fn d5_polar_graph_deterministic_and_private_focus_byte_identical() {
        let (state, _dir) = test_app_state().await;
        let router = create_router(state, WebSecurity::default());

        // Fresh empty graph starts with zero pre-seeded nodes.
        let (s_empty, _, b_empty) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/graph/frame")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"viewer":"bob","focus":"obj-root"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(s_empty, StatusCode::BAD_REQUEST);
        let empty_j: Value = serde_json::from_slice(&b_empty).unwrap();
        assert_eq!(empty_j["error"], "focus_unavailable");

        // Ingest real graph dataset via POST /api/graph/dataset.
        let (s_ds, _, b_ds) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/graph/dataset")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "objects": [
                            { "id": "obj-root", "kind": "note", "label": "Root Design Note", "author": "alice", "created_claim": "2026-11-01T10:00:00Z", "readable_by": ["alice", "bob"] },
                            { "id": "obj-reply-1", "kind": "note", "label": "Peer Review Comment", "author": "bob", "created_claim": "2026-11-04T10:00:00Z", "readable_by": ["alice", "bob"] },
                            { "id": "obj-quote-1", "kind": "note", "label": "Spec Excerpt", "author": "alice", "created_claim": "2026-11-05T10:00:00Z", "readable_by": ["alice", "bob"] },
                            { "id": "obj-private", "kind": "note", "label": "Top Secret Private Note", "author": "alice", "created_claim": "2026-11-08T10:00:00Z", "readable_by": ["alice"] }
                        ],
                        "links": [
                            { "id": "lnk-reply", "verb": "reply", "source": "obj-reply-1", "target": "obj-root", "author": "bob", "created_claim": "2026-11-04T10:01:00Z", "readable_by": ["alice", "bob"] },
                            { "id": "lnk-quote", "verb": "quote", "source": "obj-root", "target": "obj-quote-1", "author": "alice", "created_claim": "2026-11-05T10:01:00Z", "readable_by": ["alice", "bob"] },
                            { "id": "lnk-mention-cross", "verb": "mention", "source": "obj-reply-1", "target": "obj-quote-1", "author": "bob", "created_claim": "2026-11-06T12:00:00Z", "readable_by": ["alice", "bob"] },
                            { "id": "lnk-priv", "verb": "mention", "source": "obj-root", "target": "obj-private", "author": "alice", "created_claim": "2026-11-08T10:01:00Z", "readable_by": ["alice"] }
                        ]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s_ds, StatusCode::OK);
        let ds_j: Value = serde_json::from_slice(&b_ds).unwrap();
        assert_eq!(ds_j["object_count"], 4);
        assert_eq!(ds_j["link_count"], 4);

        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/graph/frame")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"viewer":"bob","focus":"obj-root","radius":2,"budget":50}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let frame: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(frame["focus"], "obj-root");
        assert!(frame["treeFloor"].as_str().unwrap().contains("<- reply:"));
        assert!(frame["treeFloor"].as_str().unwrap().contains("-> quote:"));
        assert!(
            frame["treeFloor"]
                .as_str()
                .unwrap()
                .contains("also linked:")
        );
        assert!(
            !frame["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["id"] == "obj-private")
        );

        // Private & missing focus return byte-identical 400 focus_unavailable
        let (sp, _, bp) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/graph/frame")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"viewer":"bob","focus":"obj-private"}"#))
                .unwrap(),
        )
        .await;
        let (sm, _, bm) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/graph/frame")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"viewer":"bob","focus":"obj-does-not-exist"}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(sp, StatusCode::BAD_REQUEST);
        assert_eq!(sm, StatusCode::BAD_REQUEST);
        assert_eq!(bp, bm);
    }

    #[derive(Debug)]
    struct TestWasmNativeExecutor {
        apps_root: PathBuf,
        instances: std::sync::Mutex<BTreeMap<String, id_worlds::sandbox::WorldInstance>>,
    }

    impl TestWasmNativeExecutor {
        fn new() -> Self {
            let apps_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("apps");
            Self {
                apps_root,
                instances: std::sync::Mutex::new(BTreeMap::new()),
            }
        }

        fn wasm_path(&self, app_id: &str) -> Option<PathBuf> {
            let path = self
                .apps_root
                .join(app_id)
                .join("program")
                .join(format!("{app_id}.wasm"));
            path.is_file().then_some(path)
        }

        fn compile_sandbox(
            &self,
            app_id: &str,
        ) -> Option<Result<id_worlds::sandbox::Sandbox, String>> {
            let path = self.wasm_path(app_id)?;
            let bytes = match std::fs::read(&path) {
                Ok(b) => b,
                Err(err) => return Some(Err(format!("read {}: {err}", path.display()))),
            };
            Some(
                id_worlds::sandbox::Sandbox::compile(
                    &bytes,
                    id_worlds::sandbox::SandboxLimits::default(),
                )
                .map_err(|err| format!("compile {}: {err}", path.display())),
            )
        }
    }

    impl NativeAppExecutor for TestWasmNativeExecutor {
        fn supports_app(&self, app_id: &str, platform_id: &str) -> bool {
            matches!(platform_id, "roc-html" | "roc-gopher" | "roc-gemini")
                && self.wasm_path(app_id).is_some()
        }

        fn render_view(
            &self,
            app_id: &str,
            platform_id: &str,
        ) -> Option<Result<NativeAppView, String>> {
            if !self.supports_app(app_id, platform_id) {
                return None;
            }
            let mut guard = self.instances.lock().unwrap();
            if !guard.contains_key(app_id) {
                let sandbox = match self.compile_sandbox(app_id)? {
                    Ok(sb) => sb,
                    Err(err) => return Some(Err(err)),
                };
                let inst = match sandbox.instantiate(1) {
                    Ok(i) => i,
                    Err(err) => return Some(Err(err.to_string())),
                };
                guard.insert(app_id.to_owned(), inst);
            }
            let inst = guard.get_mut(app_id)?;
            Some(
                inst.view()
                    .map_err(|e| e.to_string())
                    .map(|bytes| NativeAppView {
                        app_id: app_id.to_owned(),
                        title: app_id.to_owned(),
                        raw_view: String::from_utf8_lossy(&bytes).into_owned(),
                    }),
            )
        }

        fn apply_input(
            &self,
            app_id: &str,
            platform_id: &str,
            input: &str,
        ) -> Option<Result<NativeAppView, String>> {
            if !self.supports_app(app_id, platform_id) {
                return None;
            }
            let mut guard = self.instances.lock().unwrap();
            if !guard.contains_key(app_id) {
                let sandbox = match self.compile_sandbox(app_id)? {
                    Ok(sb) => sb,
                    Err(err) => return Some(Err(err)),
                };
                let inst = match sandbox.instantiate(1) {
                    Ok(i) => i,
                    Err(err) => return Some(Err(err.to_string())),
                };
                guard.insert(app_id.to_owned(), inst);
            }
            let inst = guard.get_mut(app_id)?;
            if let Err(err) = inst.update(1, input.as_bytes()) {
                return Some(Err(err.to_string()));
            }
            Some(
                inst.view()
                    .map_err(|e| e.to_string())
                    .map(|bytes| NativeAppView {
                        app_id: app_id.to_owned(),
                        title: app_id.to_owned(),
                        raw_view: String::from_utf8_lossy(&bytes).into_owned(),
                    }),
            )
        }

        fn render_with_transient_input(
            &self,
            app_id: &str,
            platform_id: &str,
            input: &str,
        ) -> Option<Result<NativeAppView, String>> {
            if !self.supports_app(app_id, platform_id) {
                return None;
            }
            let sandbox = match self.compile_sandbox(app_id)? {
                Ok(sb) => sb,
                Err(err) => return Some(Err(err)),
            };
            let mut inst = match sandbox.instantiate(1) {
                Ok(i) => i,
                Err(err) => return Some(Err(err.to_string())),
            };
            if let Err(err) = inst.update(1, input.as_bytes()) {
                return Some(Err(err.to_string()));
            }
            Some(
                inst.view()
                    .map_err(|e| e.to_string())
                    .map(|bytes| NativeAppView {
                        app_id: app_id.to_owned(),
                        title: app_id.to_owned(),
                        raw_view: String::from_utf8_lossy(&bytes).into_owned(),
                    }),
            )
        }
    }

    #[tokio::test]
    async fn native_embed_and_compat_gateways_emit_clean_semantic_html() {
        let (state, _dir) = test_app_state().await;
        let executor = Arc::new(TestWasmNativeExecutor::new());
        state.default_home.set_native_app_executor(executor.clone());
        let router = create_router(state, WebSecurity::default());

        // The apps' program/*.wasm files are untracked Roc build artifacts (each program
        // directory's .gitignore carries `*.wasm`; only tic-tac-toe's is committed). They are
        // built by the nix check and by each program's build.sh, so in a plain cargo-test
        // checkout they are absent, the executor supports nothing, and the routes honestly
        // answer 404 (code#20577). Sections whose program artifact is missing are skipped
        // with a note instead of failing; where the artifacts are built, every section runs.
        let has_wasm = |app_id: &str| executor.wasm_path(app_id).is_some();
        let skip = |app_id: &str| {
            eprintln!(
                "skipping {app_id}: apps/{app_id}/program/{app_id}.wasm not built in this checkout"
            )
        };

        if has_wasm("phpbb") {
            // 1. phpbb native zero-WASM semantic HTML5 from real Wasmtime execution
            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .uri("/native/phpbb")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let phpbb = String::from_utf8(b).unwrap();
            assert!(phpbb.contains("<main"));
            assert!(phpbb.contains("<nav"));
            assert!(phpbb.contains("<table"));
            assert!(phpbb.contains("<form"));
            assert!(phpbb.contains("<label for="));
            assert!(!phpbb.contains("<input type=\"hidden\""));
            assert!(!phpbb.contains(".wasm"));
            assert!(!phpbb.contains("<canvas"));
        } else {
            skip("phpbb");
        }

        if has_wasm("sheets") {
            // 2. sheets live Wasmtime formula recomputation on POST /native/sheets
            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .method("POST")
                    .uri("/native/sheets")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from("input=SET+A1+42"))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let sheets = String::from_utf8(b).unwrap();
            assert!(
                sheets.contains("SET_OK A1=42"),
                "sheets missing SET_OK: {sheets}"
            );
            assert!(
                sheets.contains("<td>92</td>"),
                "sheets missing recomputed B1=92"
            );
            assert!(
                sheets.contains("<td>138</td>"),
                "sheets missing recomputed B2=138"
            );
        } else {
            skip("sheets");
        }

        if has_wasm("default-view") {
            // 3. default-view <embed-slot kind="wasm"> lowers to pure semantic fallback on /native
            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .uri("/native/default-view")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let dv_native = String::from_utf8(b).unwrap();
            assert!(!dv_native.contains("<roc-wasm-app"));
            assert!(!dv_native.contains(".wasm"));
        } else {
            skip("default-view");
        }

        // 4. tic-tac-toe (plain text) and chess (WorldSurface::Screen)
        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/native/tic-tac-toe")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("input=0"))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let ttt = String::from_utf8(b).unwrap();
        assert!(
            ttt.contains("X--------  plays=1 next=O"),
            "ttt output: {ttt}"
        );

        if has_wasm("chess") {
            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .uri("/native/chess")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let chess = String::from_utf8(b).unwrap();
            assert!(chess.contains("<pre"));
            assert!(chess.contains("<form"));
        } else {
            skip("chess");
        }

        if has_wasm("html-viewer") {
            // 5. html-viewer real Wasmtime sanitizer for unsafe vs safe ?url=
            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .uri("/native/html-viewer?url=javascript:alert(1)")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let hv_bad = String::from_utf8(b).unwrap();
            assert!(hv_bad.contains("neutralized_urls=1"), "hv_bad: {hv_bad}");
            assert!(hv_bad.contains("(blocked)"), "hv_bad: {hv_bad}");
            assert!(!hv_bad.to_ascii_lowercase().contains("javascript:"));

            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .uri("/native/html-viewer?url=https://example.invalid/doc")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let hv_ok = String::from_utf8(b).unwrap();
            assert!(
                hv_ok.contains("href=\"https://example.invalid/doc\""),
                "hv_ok: {hv_ok}"
            );
        } else {
            skip("html-viewer");
        }

        if has_wasm("default-view") {
            // 6. /embed/default-view emits <roc-wasm-app> + <noscript> + embed.mjs
            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .uri("/embed/default-view")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let embed = String::from_utf8(b).unwrap();
            assert!(embed.contains("<roc-wasm-app"));
            assert!(embed.contains("<noscript>"));
            assert!(embed.contains("/static/roc-web-wasm/embed.mjs"));
        } else {
            skip("default-view");
        }

        if has_wasm("docs-viewer") {
            // 7. Gopher & Gemini compat gateways run real docs-viewer.wasm transient input
            for route in [
                "/compat/gopher/docs-viewer/next",
                "/compat/gemini/docs-viewer/next",
            ] {
                let (s, _, b) = send_req(
                    &router,
                    Request::builder().uri(route).body(Body::empty()).unwrap(),
                )
                .await;
                assert_eq!(s, StatusCode::OK);
                let html = String::from_utf8(b).unwrap();
                assert!(html.contains("[1]"));
                assert!(html.contains("<main"));
                assert!(html.contains("Portable Document Export"), "{route}: {html}");
                assert!(!html.contains("<script"));
            }
        } else {
            skip("docs-viewer");
        }

        // 8. Unknown apps strictly return 404 across native, embed, gopher, and gemini
        for missing in [
            "/native/nonexistent-app",
            "/embed/nonexistent-app",
            "/compat/gopher/nonexistent-app/",
            "/compat/gemini/nonexistent-app/",
        ] {
            let (s, _, _) = send_req(
                &router,
                Request::builder().uri(missing).body(Body::empty()).unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::NOT_FOUND, "expected 404 for {missing}");
        }
    }

    #[tokio::test]
    async fn sheets_notebook_files_qr_and_protocol_security_apis_work() {
        let (state, _dir) = test_app_state().await;
        let home = Arc::clone(&state.default_home);
        let router = create_router(state, WebSecurity::default());

        // Sheets DAG + cycle + sandbox refusal
        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/sheets/eval")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"cells":{"A1":"10","A2":"20","A3":"30","B1":"=sum(A1:A3)","B2":"=round(B1 * 1.5, 2)","C1":"=C2","C2":"=C1","D1":"=__import__('os').system('id')"}}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let j: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(j["values"]["B1"], 60);
        assert_eq!(j["values"]["B2"], 90);
        assert_eq!(j["values"]["C1"], "#CYCLE!");
        assert_eq!(j["values"]["D1"], "#ERR: sandbox_forbidden");

        // Notebook DAG
        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/notebook/run")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"mode":"roclet","cells":[{"id":"c2","cell_type":"code","source":"y = x * 2","deps":["c1"]},{"id":"c1","cell_type":"code","source":"x = 21","deps":[]}]}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let nb: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(nb["nbformat"], 4);
        assert_eq!(nb["executionOrder"], json!(["c1", "c2"]));

        // File explorer path traversal refusal
        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .uri("/api/files/read?path=../secret.txt&grant=client.file.read")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let fr: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(fr["error"], "path_traversal_refused");

        // QR D1 canonical roundtrip (101c -> v5-M Alphanumeric)
        let uri = format!(
            "id://any/graph/v2/obj/raw-blake3-256.{}",
            blake3_hex(b"hello")
        );
        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/qr/encode")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "text": uri, "isD1Uri": true })).unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let qr: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(qr["mode"], "Alphanumeric");
        assert_eq!(qr["version"], 5);
        assert!(
            qr["svg"]
                .as_str()
                .unwrap()
                .contains("shape-rendering=\"crispEdges\"")
        );

        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/qr/decode")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "matrix": qr["matrix"], "asD1Uri": true }))
                        .unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let dec: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(dec["canonicalUri"], uri);

        // Genuine ISO/IEC 18004 cross-checks via id_core::qr::{decode_svg, decode_halfblock, decode_ascii}
        let expected_upper = uri.to_ascii_uppercase();
        assert_eq!(
            id_core::qr::decode_svg(qr["svg"].as_str().unwrap()).unwrap(),
            expected_upper
        );
        assert_eq!(
            id_core::qr::decode_halfblock(qr["halfblock"].as_str().unwrap()).unwrap(),
            expected_upper
        );
        assert_eq!(
            id_core::qr::decode_ascii(qr["ascii"].as_str().unwrap()).unwrap(),
            expected_upper
        );

        // Explicit ecLevel: "H" + decode via SVG + InvalidMatrixSize / FormatError
        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/qr/encode")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"text":"HELLO-QR-H","ecLevel":"H"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let qr_h: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(qr_h["ecLevel"], "H");
        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/qr/decode")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "svg": qr_h["svg"] })).unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let dec_h: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(dec_h["text"], "HELLO-QR-H");

        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/qr/decode")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"matrix":[[true,false],[false]]}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        let bad_sz: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(bad_sz["error"], "InvalidMatrixSize");

        // Protocol gates: Telnet plaintext refused, SSH raw PTY refused, Transport downgrade refused
        let (s, _, _) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/telnet-viewer/connect")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"host":"example.invalid"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);

        // Unconfigured SSH host key MUST fail closed (no hardcoded fixture fingerprint!)
        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/ssh-viewer/connect")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"presentedFingerprint":"SHA256:test-ssh-fp-1","requestRawPty":false}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let uncfg: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(uncfg["error"], "ssh_host_key_unconfigured");

        // Once configured with a live host-key fingerprint, raw PTY still requires explicit cap.
        home.set_default_ssh_expected_fp("SHA256:test-ssh-fp-1");
        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/ssh-viewer/connect")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"presentedFingerprint":"SHA256:test-ssh-fp-1","requestRawPty":true,"rawPtyCapabilityGranted":false}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let ssh: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(ssh["error"], "raw_pty_capability_required");
        assert_eq!(ssh["grantedSurface"], "osc133_command_blocks");

        // Transport sign + asymmetric dispatch + downgrade check
        let (_, _, sb) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/transport/sign")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"payload":{"msg":"hi"}}"#))
                .unwrap(),
        )
        .await;
        let signed: Value = serde_json::from_slice(&sb).unwrap();
        let sig_hex = signed["sigHex"].as_str().unwrap();

        let (s, _, db) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/transport/dispatch")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "send_adapter": "id-mail-smtp",
                        "reply_route": { "adapter": "id-fax-receive", "address": "+15550100" },
                        "required_level": "write-capable",
                        "payload": { "msg": "hi" },
                        "signatureHex": sig_hex
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let disp: Value = serde_json::from_slice(&db).unwrap();
        assert_eq!(disp["asymmetric"], true);
        assert_eq!(disp["receipt"]["via"], "id-fax-receive");

        // Layout inspect Tier 3 wildcard exclusion
        let (s, _, _) = send_req(
            &router,
            Request::builder()
                .uri("/api/layout/inspect?tier=3&caps=*")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);

        let (s, _, _) = send_req(
            &router,
            Request::builder()
                .uri("/api/layout/inspect?tier=3&caps=layout.inspect.background")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
    }

    async fn try_persistent_app_state(
        dir: &FsPath,
    ) -> anyhow::Result<(
        AppState,
        iroh_blobs::store::fs::FsStore,
        iroh::Endpoint,
        iroh_docs::protocol::Docs,
    )> {
        let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(iroh::RelayMode::Disabled)
            .bind()
            .await?;
        let fs_store = iroh_blobs::store::fs::FsStore::load(dir.join("blobs")).await?;
        let api_store: iroh_blobs::api::Store = fs_store.clone().into();
        let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
        let docs = iroh_docs::protocol::Docs::memory()
            .spawn(endpoint.clone(), api_store.clone(), gossip)
            .await?;
        let tag_store = Arc::new(
            id_store::tags::TagStore::init_in(&docs, "default-home-persist", dir.join("meta"))
                .await?,
        );
        let state = match AppState::new(
            api_store,
            None,
            "persist-node".to_owned(),
            tag_store,
            [9u8; 32],
            dir.join(".identity.redb"),
        )
        .await
        {
            Ok(state) => state,
            Err(err) => {
                drop(docs);
                drop(endpoint);
                let _ = fs_store.shutdown().await;
                return Err(err);
            }
        };
        Ok((state, fs_store, endpoint, docs))
    }

    fn find_qotd_date_for_index(corpus_len: usize, target_idx: usize) -> String {
        for day in 1u32..=500 {
            let date = format!("2026-12-{day:03}");
            let digest = blake3_bytes(format!("qotd:{date}").as_bytes());
            if usize::from(digest[0]) % corpus_len == target_idx {
                return date;
            }
        }
        String::from("2026-12-001")
    }

    #[tokio::test]
    async fn default_home_http_mutations_survive_full_appstate_drop_and_restart() {
        use futures_lite::StreamExt as _;

        let dir = tempfile::tempdir().unwrap();
        let scoped_payload = "Shared #176 persisted payload";
        let scoped_hash: String;
        let pre_restart_sig: String;
        let pre_restart_pub: String;

        // Boot #1: mutate every persistent subsystem through real HTTP endpoints.
        {
            let (state1, fs_store1, endpoint1, docs1) =
                try_persistent_app_state(dir.path()).await.unwrap();
            let home1 = Arc::clone(&state1.default_home);
            let router1 = create_router(state1, WebSecurity::default());

            // 1. QOTD submit -> q-5
            let (s, _, b) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/api/qotd")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"author":"Ada Lovelace","text":"Persisted daily quote."}"#,
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::CREATED);
            let qj: Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(qj["quote"]["id"], "q-5");

            // 2. Stream JSON post with XSS payload -> st-5
            let (s, _, b) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/api/stream/post")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::ACCEPT, "application/json")
                    .body(Body::from(
                        r#"{"kind":"chat","author":"mallory","body":"<script>window.__xss=1</script>persist-xss"}"#,
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::CREATED);
            let st5: Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(st5["entry"]["id"], "st-5");

            // 3. Stream zero-JS form POST -> st-6 (303 redirect)
            let (s, h, _) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/api/stream/post")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(
                        "kind=chat&author=formuser&replyTo=st-1&body=persisted+form+reply",
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::SEE_OTHER);
            assert_eq!(h.get(header::LOCATION).unwrap(), "/?view=stream");

            // 4. Stream reply API -> st-7
            let (s, _, b) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/api/stream/reply")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"kind":"chat","author":"bob","replyTo":"st-5","body":"persisted api reply"}"#,
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::CREATED);
            let st7: Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(st7["entry"]["id"], "st-7");

            // 5. Stream v2 app_result -> st-8 (200 OK + "item")
            let (s, _, b) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/api/stream")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"kind":"app_result","app_result":{"app_id":"chess","result_kind":"match","outcome":"1-0","summary":"persisted chess match"}}"#,
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let st8: Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(st8["item"]["id"], "st-8");

            // 6. Session with XSS-hostile app_id in background -> sess-live-2
            let (s, _, b) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/api/sessions")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"app_id":"obsidian</script><img src=x>","status":"background","slot_id":"slot-bg-2"}"#,
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::CREATED);
            let sj: Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(sj["session"]["session_id"], "sess-live-2");

            // 7. Scoped #176 stores with identical content across two scopes
            let (s, _, b1) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/scope/scope-a/store")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "alias": "a-note.md",
                            "content": scoped_payload
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::CREATED);
            let sc1: Value = serde_json::from_slice(&b1).unwrap();

            let (s, _, b2) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/scope/scope-b/store")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "alias": "b-note.md",
                            "content": scoped_payload
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::CREATED);
            let sc2: Value = serde_json::from_slice(&b2).unwrap();
            assert_eq!(sc1["hash"], sc2["hash"]);
            scoped_hash = sc1["hash"].as_str().unwrap().to_owned();

            // 8. Gemini TOFU first-use pin
            let (s, _, b) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/api/gemini-viewer/check")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"action":"verify_tofu","host":"gemini.example","port":1965,"actualFingerprint":"SHA256:persisted-cert-1"}"#,
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let tj: Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(tj["tofuStatus"], "first_use");

            // 9. Transport sign (must stay verifiable after restart)
            let (s, _, b) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/api/transport/sign")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"payload":{"msg":"survives-restart"}}"#))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let sigj: Value = serde_json::from_slice(&b).unwrap();
            pre_restart_sig = sigj["sigHex"].as_str().unwrap().to_owned();
            pre_restart_pub = sigj["signerPubHex"].as_str().unwrap().to_owned();

            // 10. Durable capability revocation
            home1
                .revoke_cap("cap-custom-revoked".to_owned())
                .await
                .unwrap();

            // Confirm untagged blob mirror is in FsStore and tags list is empty.
            let expected_iroh_hash = iroh_blobs::Hash::new(scoped_payload.as_bytes());
            assert!(fs_store1.blobs().has(expected_iroh_hash).await.unwrap());
            let tags1: Vec<_> = fs_store1
                .tags()
                .list()
                .await
                .unwrap()
                .try_collect()
                .await
                .unwrap();
            assert!(tags1.is_empty(), "expected zero iroh tags, found {tags1:?}");

            // Cleanly tear down Boot #1 (drop handles BEFORE FsStore::shutdown).
            drop(router1);
            drop(home1);
            drop(docs1);
            drop(endpoint1);
            fs_store1.shutdown().await.unwrap();
        }

        // Boot #2: fresh FsStore + fresh AppState on the exact same directory.
        let (state2, fs_store2, endpoint2, docs2) =
            try_persistent_app_state(dir.path()).await.unwrap();
        let home2 = Arc::clone(&state2.default_home);
        let router2 = create_router(state2, WebSecurity::default());

        // 1. QOTD q-5 survives restart & next POST gets q-6
        let date_hitting_q5 = find_qotd_date_for_index(5, 4);
        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .uri(format!("/api/qotd?date={date_hitting_q5}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let q5: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(q5["id"], "q-5");
        assert_eq!(q5["author"], "Ada Lovelace");
        assert_eq!(q5["text"], "Persisted daily quote.");

        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .method("POST")
                .uri("/api/qotd")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"author":"Grace Hopper","text":"Post-restart quote."}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let q6: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(q6["quote"]["id"], "q-6");

        // 2. Stream entries st-1..st-8 survive & next POST gets st-9
        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .uri("/api/stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let stream_json: Value = serde_json::from_slice(&b).unwrap();
        let entries = stream_json["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 8);
        assert_eq!(entries[4]["id"], "st-5");
        assert_eq!(entries[5]["id"], "st-6");
        assert_eq!(entries[5]["body"], "persisted form reply");
        assert_eq!(entries[6]["id"], "st-7");
        assert_eq!(entries[6]["replyTo"], "st-5");
        assert_eq!(entries[7]["id"], "st-8");
        assert_eq!(entries[7]["kind"], "app_result");

        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .method("POST")
                .uri("/api/stream/post")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json")
                .body(Body::from(
                    r#"{"kind":"chat","author":"alice","body":"after restart"}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let st9: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(st9["entry"]["id"], "st-9");

        // 3. SSR HTML GET / & GET /?mode=zero-js reflect persisted sessions & XSS escaping
        let (s, _, b) = send_req(
            &router2,
            Request::builder().uri("/").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let html = String::from_utf8(b).unwrap();
        assert!(!html.contains("<script>window.__xss=1</script>"));
        assert!(html.contains("&lt;script&gt;window.__xss=1&lt;/script&gt;persist-xss"));
        assert!(html.contains("data-session-id=\"sess-live-2\""));
        assert!(html.contains("data-bg-count=\"2\""));
        assert!(html.contains("Background (2)"));
        assert!(html.contains("obsidian&lt;/script&gt;&lt;img src=x&gt;"));
        assert!(!html.contains("</script><img"));
        assert!(!html.contains("<img src=x"));
        assert!(html.contains("\\u003c/script\\u003e"));
        let pool_prefix = "const initialSessionsPayload = ";
        let pool_suffix = ";\nconst activeDocId = ";
        let pool_start = html
            .find(pool_prefix)
            .expect("initialSessionsPayload initializer missing")
            + pool_prefix.len();
        let pool_end = html[pool_start..]
            .find(pool_suffix)
            .expect("initialSessionsPayload terminator missing")
            + pool_start;
        let parsed_pool: Value = serde_json::from_str(&html[pool_start..pool_end]).unwrap();
        assert_eq!(parsed_pool["nextId"], 3);
        let parsed_sessions = parsed_pool["sessions"].as_array().unwrap();
        assert_eq!(parsed_sessions.len(), 2);
        assert_eq!(parsed_sessions[1]["session_id"], "sess-live-2");
        assert_eq!(parsed_sessions[1]["app_id"], "obsidian</script><img src=x>");

        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .uri("/?mode=zero-js")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let nojs = String::from_utf8(b).unwrap();
        assert!(!nojs.contains("<script"));
        assert!(nojs.contains("data-session-id=\"sess-live-2\""));
        assert!(nojs.contains("data-bg-count=\"2\""));

        // 4. Sessions API survives & next POST gets sess-live-3
        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .uri("/api/sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let sess_list: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(sess_list["backgroundCount"], 2);
        assert_eq!(sess_list["sessions"].as_array().unwrap().len(), 2);

        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .method("POST")
                .uri("/api/sessions")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"app_id":"chess"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let sess3: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(sess3["session"]["session_id"], "sess-live-3");

        // 5. Scoped #176 hashes resolve with strict isolation after restart
        let (s, h, _) = send_req(
            &router2,
            Request::builder()
                .uri(format!("/scope/scope-a/hash/{scoped_hash}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FOUND);
        assert_eq!(
            h.get(header::LOCATION).unwrap(),
            "/scope/scope-a/file/a-note.md"
        );

        let (s, h, _) = send_req(
            &router2,
            Request::builder()
                .uri(format!("/scope/scope-b/hash/{scoped_hash}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FOUND);
        assert_eq!(
            h.get(header::LOCATION).unwrap(),
            "/scope/scope-b/file/b-note.md"
        );

        let (s, h, _) = send_req(
            &router2,
            Request::builder()
                .uri(format!("/hash/{scoped_hash}?scope=scope-b"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FOUND);
        assert_eq!(
            h.get(header::LOCATION).unwrap(),
            "/scope/scope-b/file/b-note.md"
        );

        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .uri("/scope/scope-b/file/b-note.md")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(String::from_utf8(b).unwrap(), scoped_payload);

        // 6. Gemini TOFU pin survives restart and rejects rotated fingerprint
        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .method("POST")
                .uri("/api/gemini-viewer/check")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"action":"verify_tofu","host":"gemini.example","port":1965,"actualFingerprint":"SHA256:attacker-cert"}"#,
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let mm: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(mm["error"], "tofu_mismatch");
        assert_eq!(mm["expectedFingerprint"], "SHA256:persisted-cert-1");

        // 7. Carrier signing key survives restart -> pre-restart signature verifies!
        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .uri("/api/transport/adapters")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let ad: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(ad["carrierPubHex"], pre_restart_pub);

        let (s, _, _) = send_req(
            &router2,
            Request::builder()
                .method("POST")
                .uri("/api/transport/dispatch")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "send_adapter": "id-mail-smtp",
                        "reply_route": { "adapter": "id-fax-receive", "address": "+15550100" },
                        "required_level": "write-capable",
                        "payload": { "msg": "survives-restart" },
                        "signatureHex": pre_restart_sig
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 8. Persisted revoke_cap rejects dispatch after restart
        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .method("POST")
                .uri("/api/transport/dispatch")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "send_adapter": "id-mail-smtp",
                        "reply_route": { "adapter": "id-fax-receive", "address": "+15550100" },
                        "required_level": "write-capable",
                        "payload": { "msg": "survives-restart" },
                        "signatureHex": pre_restart_sig,
                        "capability_ref": "cap-custom-revoked"
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let rev: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(rev["error"], "capability_revoked_at_receipt");

        // 9. Zero leakage into GET /files or iroh_blobs tags, while blob remains mirrored
        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .uri("/files")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let files_body = String::from_utf8(b).unwrap();
        assert!(!files_body.contains(".default-home"));
        assert!(!files_body.contains("auto-"));

        assert!(
            fs_store2
                .blobs()
                .has(iroh_blobs::Hash::new(scoped_payload.as_bytes()))
                .await
                .unwrap()
        );
        let tags2: Vec<_> = fs_store2
            .tags()
            .list()
            .await
            .unwrap()
            .try_collect()
            .await
            .unwrap();
        assert!(
            tags2.is_empty(),
            "expected zero iroh tags after restart, found {tags2:?}"
        );

        // 10. Journal hash chain verifies cleanly
        assert!(home2.store().unwrap().verify_journal().unwrap() >= 10);

        drop(router2);
        drop(home2);
        drop(docs2);
        drop(endpoint2);
        fs_store2.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn ws_stream_inbound_message_persists_across_restart() {
        use futures_util::{SinkExt as _, StreamExt as _};
        use tokio_tungstenite::tungstenite::Message as ClientMsg;

        let dir = tempfile::tempdir().unwrap();
        let expected_author;

        // Boot #1: live TCP server + WebSocket inbound write
        {
            let (state1, fs_store1, endpoint1, docs1) =
                try_persistent_app_state(dir.path()).await.unwrap();
            let (identity_token, writer) = state1
                .identity
                .register(Some("registered-ws-writer".to_owned()))
                .await
                .unwrap();
            expected_author = format!("client:{}", writer.client_id);
            let router1 = create_router(state1, WebSecurity::default());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
            let server_handle = tokio::spawn(async move {
                axum::serve(listener, router1)
                    .with_graceful_shutdown(async {
                        let _ = shutdown_rx.await;
                    })
                    .await
                    .unwrap();
            });

            let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/stream"))
                .await
                .unwrap();

            // Consume initial snapshot frame
            let snap_msg = tokio::time::timeout(std::time::Duration::from_secs(5), ws.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let snap_val: Value = serde_json::from_str(snap_msg.to_text().unwrap()).unwrap();
            assert_eq!(snap_val["type"], "snapshot");

            ws.send(ClientMsg::Text(
                json!({ "type": "auth", "token": identity_token })
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
            let auth_msg = tokio::time::timeout(std::time::Duration::from_secs(5), ws.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let auth_val: Value = serde_json::from_str(auth_msg.to_text().unwrap()).unwrap();
            assert_eq!(auth_val["type"], "authenticated");

            // The registered identity overrides a client-supplied author.
            ws.send(ClientMsg::Text(
                r#"{"kind":"chat","author":"mallory","body":"ws-persisted-msg"}"#.into(),
            ))
            .await
            .unwrap();

            let entry_msg = tokio::time::timeout(std::time::Duration::from_secs(5), ws.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let entry_val: Value = serde_json::from_str(entry_msg.to_text().unwrap()).unwrap();
            assert_eq!(entry_val["type"], "entry");
            assert_eq!(entry_val["entry"]["id"], "st-5");
            assert_eq!(entry_val["entry"]["body"], "ws-persisted-msg");

            let _ = ws.close(None).await;
            drop(ws);
            let _ = shutdown_tx.send(());
            server_handle.await.unwrap();
            drop(docs1);
            drop(endpoint1);
            fs_store1.shutdown().await.unwrap();
        }

        // Boot #2: verify WS message survived restart
        let (state2, fs_store2, endpoint2, docs2) =
            try_persistent_app_state(dir.path()).await.unwrap();
        let home2 = Arc::clone(&state2.default_home);
        let router2 = create_router(state2, WebSecurity::default());

        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .uri("/api/stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let stream_json: Value = serde_json::from_slice(&b).unwrap();
        let entries = stream_json["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[4]["id"], "st-5");
        assert_eq!(entries[4]["author"], expected_author);
        assert_eq!(entries[4]["body"], "ws-persisted-msg");
        assert_eq!(home2.store().unwrap().verify_journal().unwrap(), 2);

        drop(router2);
        drop(home2);
        drop(docs2);
        drop(endpoint2);
        fs_store2.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn ws_stream_rejects_unauthenticated_writes() {
        use futures_util::{SinkExt as _, StreamExt as _};
        use tokio_tungstenite::tungstenite::Message as ClientMsg;

        let (state, _dir) = test_app_state().await;
        let home = Arc::clone(&state.default_home);
        let router = create_router(state, WebSecurity::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });

        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/stream"))
            .await
            .unwrap();
        let snapshot = tokio::time::timeout(std::time::Duration::from_secs(5), ws.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let snapshot: Value = serde_json::from_str(snapshot.to_text().unwrap()).unwrap();
        assert_eq!(snapshot["type"], "snapshot");

        ws.send(ClientMsg::Text(
            r#"{"kind":"chat","author":"mallory","body":"unauthorized"}"#.into(),
        ))
        .await
        .unwrap();

        let response = tokio::time::timeout(std::time::Duration::from_secs(5), ws.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let frame: Value = serde_json::from_str(response.to_text().unwrap()).unwrap();
        assert_eq!(frame["type"], "error");
        assert_eq!(frame["error"], "authentication_required");
        assert!(
            !home
                .snapshot_stream()
                .iter()
                .any(|entry| entry.body == "unauthorized")
        );
    }

    #[tokio::test]
    async fn ws_stream_closes_on_a_message_over_the_cap_and_stores_nothing() {
        use futures_util::{SinkExt as _, StreamExt as _};
        use tokio_tungstenite::tungstenite::Message as ClientMsg;

        type Client = tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >;
        async fn next(
            ws: &mut Client,
        ) -> Result<
            Option<Result<ClientMsg, tokio_tungstenite::tungstenite::Error>>,
            tokio::time::error::Elapsed,
        > {
            tokio::time::timeout(std::time::Duration::from_secs(10), ws.next()).await
        }

        let (state, _dir) = test_app_state().await;
        let (identity_token, _) = state
            .identity
            .register(Some("stream-cap-test".to_owned()))
            .await
            .unwrap();
        let router = create_router(state, WebSecurity::default());
        let count = |router: Router| async move {
            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .uri("/api/stream")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let stream_json: Value = serde_json::from_slice(&b).unwrap();
            stream_json["entries"].as_array().unwrap().len()
        };
        let before = count(router.clone()).await;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let served = router.clone();
        tokio::spawn(async move {
            axum::serve(listener, served).await.unwrap();
        });

        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/stream"))
            .await
            .unwrap();
        let snapshot = next(&mut ws).await.unwrap().unwrap().unwrap();
        let snapshot: Value = serde_json::from_str(snapshot.to_text().unwrap()).unwrap();
        assert_eq!(snapshot["type"], "snapshot");
        ws.send(ClientMsg::Text(
            json!({ "type": "auth", "token": identity_token.clone() })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
        let auth = next(&mut ws).await.unwrap().unwrap().unwrap();
        let auth: Value = serde_json::from_str(auth.to_text().unwrap()).unwrap();
        assert_eq!(auth["type"], "authenticated");

        // A valid entry padded one byte past the cap: the socket refuses
        // the whole message before any of it is parsed or stored.
        let padding = crate::routes::MAX_JSON_WS_MESSAGE_BYTES
            - r#"{"kind":"chat","author":"big","body":""}"#.len()
            + 1;
        let oversized = format!(
            r#"{{"kind":"chat","author":"big","body":"{}"}}"#,
            "x".repeat(padding)
        );
        assert_eq!(
            oversized.len(),
            crate::routes::MAX_JSON_WS_MESSAGE_BYTES + 1
        );
        // The server may close mid-send, so a failed send is fine too.
        let _ = ws.send(ClientMsg::Text(oversized.into())).await;
        loop {
            match next(&mut ws)
                .await
                .expect("oversized message did not close /ws/stream")
            {
                None | Some(Err(_) | Ok(ClientMsg::Close(_))) => break,
                Some(Ok(ClientMsg::Text(text))) => {
                    let frame: Value = serde_json::from_str(text.as_str()).unwrap();
                    assert_ne!(frame["type"], "entry", "oversized post was stored: {frame}");
                }
                Some(Ok(_)) => {}
            }
        }
        assert_eq!(count(router.clone()).await, before);

        // A fresh socket still takes an ordinary post.
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/stream"))
            .await
            .unwrap();
        let _snapshot = next(&mut ws).await.unwrap().unwrap().unwrap();
        ws.send(ClientMsg::Text(
            json!({ "type": "auth", "token": identity_token.clone() })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
        let auth = next(&mut ws).await.unwrap().unwrap().unwrap();
        let auth: Value = serde_json::from_str(auth.to_text().unwrap()).unwrap();
        assert_eq!(auth["type"], "authenticated");
        ws.send(ClientMsg::Text(
            r#"{"kind":"chat","author":"small","body":"fits"}"#.into(),
        ))
        .await
        .unwrap();
        let entry = next(&mut ws).await.unwrap().unwrap().unwrap();
        let entry: Value = serde_json::from_str(entry.to_text().unwrap()).unwrap();
        assert_eq!(entry["type"], "entry");
        assert_eq!(entry["entry"]["body"], "fits");
        assert_eq!(count(router).await, before + 1);
    }

    #[tokio::test]
    async fn concurrent_stream_and_scope_writes_stay_consistent_across_restart() {
        use futures::future::join_all;
        use futures_lite::StreamExt as _;

        let dir = tempfile::tempdir().unwrap();
        let shared_payload = "concurrent-identical-content-176";
        let expected_hash = blake3_hex(shared_payload.as_bytes());

        // Boot #1: fire 16 concurrent mutations (8 stream + 4 scoped + 4 sessions)
        {
            let (state1, fs_store1, endpoint1, docs1) =
                try_persistent_app_state(dir.path()).await.unwrap();
            let router1 = create_router(state1, WebSecurity::default());

            let mut tasks = Vec::new();
            for i in 0..8usize {
                let r = router1.clone();
                tasks.push(tokio::spawn(async move {
                    let (status, _, _) = send_req(
                        &r,
                        Request::builder()
                            .method("POST")
                            .uri("/api/stream/post")
                            .header(header::CONTENT_TYPE, "application/json")
                            .header(header::ACCEPT, "application/json")
                            .body(Body::from(
                                serde_json::to_vec(&json!({
                                    "kind": "chat",
                                    "author": format!("worker-{i}"),
                                    "body": format!("concurrent-msg-{i}")
                                }))
                                .unwrap(),
                            ))
                            .unwrap(),
                    )
                    .await;
                    assert_eq!(status, StatusCode::CREATED);
                }));
            }
            for i in 0..4usize {
                let r = router1.clone();
                tasks.push(tokio::spawn(async move {
                    let (status, _, _) = send_req(
                        &r,
                        Request::builder()
                            .method("POST")
                            .uri(format!("/scope/conc-{i}/store"))
                            .header(header::CONTENT_TYPE, "application/json")
                            .body(Body::from(
                                serde_json::to_vec(&json!({
                                    "alias": format!("doc-{i}.md"),
                                    "content": shared_payload
                                }))
                                .unwrap(),
                            ))
                            .unwrap(),
                    )
                    .await;
                    assert_eq!(status, StatusCode::CREATED);
                }));
            }
            for i in 0..4usize {
                let r = router1.clone();
                tasks.push(tokio::spawn(async move {
                    let (status, _, _) = send_req(
                        &r,
                        Request::builder()
                            .method("POST")
                            .uri("/api/sessions")
                            .header(header::CONTENT_TYPE, "application/json")
                            .body(Body::from(
                                serde_json::to_vec(&json!({
                                    "app_id": format!("app-{i}"),
                                    "status": "background"
                                }))
                                .unwrap(),
                            ))
                            .unwrap(),
                    )
                    .await;
                    assert_eq!(status, StatusCode::CREATED);
                }));
            }

            for res in join_all(tasks).await {
                res.unwrap();
            }

            drop(router1);
            drop(docs1);
            drop(endpoint1);
            fs_store1.shutdown().await.unwrap();
        }

        // Boot #2: verify all 16 writes persisted with unique monotonic IDs and intact journal
        let (state2, fs_store2, endpoint2, docs2) =
            try_persistent_app_state(dir.path()).await.unwrap();
        let home2 = Arc::clone(&state2.default_home);
        let router2 = create_router(state2, WebSecurity::default());

        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .uri("/api/stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let stream_json: Value = serde_json::from_slice(&b).unwrap();
        let entries = stream_json["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 12);
        let stream_ids: BTreeSet<String> = entries
            .iter()
            .map(|e| e["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(stream_ids.len(), 12);
        for n in 1..=12 {
            assert!(stream_ids.contains(&format!("st-{n}")));
        }

        let (s, _, b) = send_req(
            &router2,
            Request::builder()
                .uri("/api/sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let sess_json: Value = serde_json::from_slice(&b).unwrap();
        let sessions = sess_json["sessions"].as_array().unwrap();
        assert_eq!(sessions.len(), 5);
        let session_ids: BTreeSet<String> = sessions
            .iter()
            .map(|item| item["session_id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(session_ids.len(), 5);
        for n in 2..=5 {
            assert!(session_ids.contains(&format!("sess-live-{n}")));
        }

        for i in 0..4usize {
            let (s, h, _) = send_req(
                &router2,
                Request::builder()
                    .uri(format!("/scope/conc-{i}/hash/{expected_hash}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::FOUND);
            assert_eq!(
                h.get(header::LOCATION).unwrap(),
                format!("/scope/conc-{i}/file/doc-{i}.md").as_str()
            );
        }

        let tags2: Vec<_> = fs_store2
            .tags()
            .list()
            .await
            .unwrap()
            .try_collect()
            .await
            .unwrap();
        assert!(
            tags2.is_empty(),
            "expected zero iroh tags after concurrent restart, found {tags2:?}"
        );
        assert_eq!(home2.store().unwrap().verify_journal().unwrap(), 17);

        drop(router2);
        drop(home2);
        drop(docs2);
        drop(endpoint2);
        fs_store2.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn corrupt_default_home_db_fails_appstate_open_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let dh_path = dir.path().join(DEFAULT_HOME_STORE_FILE_NAME);

        // 1. 0-byte truncated .default-home.redb must fail closed without leaking .identity.redb lock.
        std::fs::write(&dh_path, b"").unwrap();
        let err = try_persistent_app_state(dir.path()).await.unwrap_err();
        let _ = format!("{err}");

        // 2. Garbage bytes must also fail closed cleanly.
        std::fs::write(&dh_path, b"corrupt-default-home-bytes").unwrap();
        let err = try_persistent_app_state(dir.path()).await.unwrap_err();
        let _ = format!("{err}");

        // 3. Removing the corrupt file lets AppState::new open cleanly (proving .identity.redb lock was released).
        std::fs::remove_file(&dh_path).unwrap();
        let (state, fs_store, endpoint, docs) = try_persistent_app_state(dir.path()).await.unwrap();
        assert!(state.default_home.store().is_some());
        drop(state);
        drop(docs);
        drop(endpoint);
        fs_store.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn post_sessions_rejects_out_of_range_and_plus_prefixed_ids_without_bricking_restart() {
        let dir = tempfile::tempdir().unwrap();

        // Boot #1: reject hostile/out-of-range sess-live-* IDs, then accept normal + valid explicit IDs.
        {
            let (state1, fs_store1, endpoint1, docs1) =
                try_persistent_app_state(dir.path()).await.unwrap();
            let home1 = Arc::clone(&state1.default_home);
            let router1 = create_router(state1, WebSecurity::default());

            let rejected_ids = [
                format!("sess-live-{}", u64::MAX),
                format!("sess-live-{}", u64::MAX - 1),
                format!("sess-live-+{}", u64::MAX),
                "sess-live-0".to_owned(),
                "sess-live-1000000001".to_owned(),
                "sess-live-abc".to_owned(),
                "sess-live-".to_owned(),
            ];
            for bad_id in &rejected_ids {
                let (status, _, body) = send_req(
                    &router1,
                    Request::builder()
                        .method("POST")
                        .uri("/api/sessions")
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(
                            serde_json::to_vec(&json!({
                                "session_id": bad_id,
                                "app_id": "decks"
                            }))
                            .unwrap(),
                        ))
                        .unwrap(),
                )
                .await;
                assert_eq!(
                    status,
                    StatusCode::BAD_REQUEST,
                    "expected 400 Bad Request for session_id={bad_id:?}"
                );
                let val: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(val["ok"], false);
                assert_eq!(val["error"], "invalid_session_id");
            }
            // None of the rejected requests touched persistence or memory.
            assert_eq!(home1.store().unwrap().verify_journal().unwrap(), 1);

            // Normal auto-allocated POST /api/sessions -> 201 Created (sess-live-2).
            let (s_auto, _, b_auto) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/api/sessions")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({ "app_id": "decks" })).unwrap(),
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s_auto, StatusCode::CREATED);
            let v_auto: Value = serde_json::from_slice(&b_auto).unwrap();
            assert_eq!(v_auto["session"]["session_id"], "sess-live-2");

            // Valid explicit ID sess-live-50 -> 201 Created.
            let (s_exp, _, b_exp) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/api/sessions")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "session_id": "sess-live-50",
                            "app_id": "obsidian",
                            "status": "background"
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s_exp, StatusCode::CREATED);
            let v_exp: Value = serde_json::from_slice(&b_exp).unwrap();
            assert_eq!(v_exp["session"]["session_id"], "sess-live-50");
            assert_eq!(home1.store().unwrap().verify_journal().unwrap(), 3);

            drop(router1);
            drop(home1);
            drop(docs1);
            drop(endpoint1);
            fs_store1.shutdown().await.unwrap();
        }

        // Boot #2: clean restart, intact journal, and next auto-alloc is sess-live-51.
        let (state2, fs_store2, endpoint2, docs2) =
            try_persistent_app_state(dir.path()).await.unwrap();
        let home2 = Arc::clone(&state2.default_home);
        let router2 = create_router(state2, WebSecurity::default());
        assert_eq!(home2.store().unwrap().verify_journal().unwrap(), 3);

        let (s_post, _, b_post) = send_req(
            &router2,
            Request::builder()
                .method("POST")
                .uri("/api/sessions")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "app_id": "chess" })).unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s_post, StatusCode::CREATED);
        let v_post: Value = serde_json::from_slice(&b_post).unwrap();
        assert_eq!(v_post["session"]["session_id"], "sess-live-51");
        assert_eq!(home2.store().unwrap().verify_journal().unwrap(), 4);

        // Ephemeral (persistence: None) branch also rejects u64::MAX overflow cleanly.
        let ephemeral = DefaultHomeState::new();
        let eph_err = ephemeral
            .create_or_upsert_session(CreateSessionRequest {
                session_id: Some(format!("sess-live-{}", u64::MAX)),
                app_id: Some("decks".to_owned()),
                ..Default::default()
            })
            .await
            .unwrap_err();
        assert!(matches!(
            eph_err,
            DefaultHomeStoreError::CorruptMeta("next_session_num overflow")
        ));

        drop(router2);
        drop(home2);
        drop(docs2);
        drop(endpoint2);
        fs_store2.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn sheets_and_notebook_reject_deep_recursion_without_stack_overflow() {
        struct FormulaCase {
            label: &'static str,
            chain_len: usize,
            mk_formula: fn(usize) -> String,
        }

        let (state, _dir) = test_app_state().await;
        let router = create_router(state, WebSecurity::default());

        // 1. Deeply nested parentheses in POST /api/sheets/eval (20,000 deep)
        let nested_parens = format!("={}1{}", "(".repeat(20_000), ")".repeat(20_000));
        let (s1, _, b1) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/sheets/eval")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "cells": {
                            "A1": nested_parens,
                            "E1": "7",
                            "E2": "=E1 * 6"
                        }
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s1, StatusCode::OK);
        let v1: Value = serde_json::from_slice(&b1).unwrap();
        assert_eq!(
            v1["values"]["A1"],
            "#ERR: expression nesting depth exceeded"
        );
        assert_eq!(
            v1["errors"]["A1"],
            "#ERR: expression nesting depth exceeded"
        );
        assert_eq!(v1["values"]["E2"], 42);

        // 2. Deeply nested unary operators in POST /api/notebook/run (30,000 deep)
        let unary_chain = format!("{}1", "-".repeat(30_000));
        let (s2, _, b2) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/notebook/run")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "mode": "ipynb",
                        "cells": [
                            { "id": "c1", "cell_type": "code", "source": unary_chain },
                            { "id": "c2", "cell_type": "code", "source": "2 + 3" }
                        ]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s2, StatusCode::OK);
        let v2: Value = serde_json::from_slice(&b2).unwrap();
        let c1 = v2["cells"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "c1")
            .unwrap();
        assert_eq!(c1["outputs"][0]["output_type"], "error");
        assert_eq!(
            c1["outputs"][0]["evalue"],
            "expression nesting depth exceeded"
        );
        let c2 = v2["cells"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "c2")
            .unwrap();
        assert_eq!(c2["outputs"][0]["data"]["text/plain"], "5");

        // 3. 15,000-node acyclic deps chain in POST /api/notebook/run (mode = roclet)
        let mut roclet_cells = Vec::with_capacity(15_001);
        for i in 0..15_000 {
            roclet_cells.push(json!({
                "id": format!("c{i}"),
                "cell_type": "markdown",
                "source": "x",
                "deps": [format!("c{}", i + 1)]
            }));
        }
        roclet_cells.push(json!({
            "id": "c15000",
            "cell_type": "markdown",
            "source": "end",
            "deps": []
        }));
        let (s3, _, b3) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/notebook/run")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "mode": "roclet",
                        "cells": roclet_cells
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s3, StatusCode::OK);
        let v3: Value = serde_json::from_slice(&b3).unwrap();
        assert_eq!(v3["ok"], true);
        assert_eq!(v3["cycleDetected"], false);
        let exec_order = v3["executionOrder"].as_array().unwrap();
        assert_eq!(exec_order.len(), 15_001);
        assert_eq!(exec_order.first().unwrap(), "c15000");
        assert_eq!(exec_order.last().unwrap(), "c0");

        // 4. 10,000-cell acyclic reference chain in POST /api/sheets/eval
        let mut chain_cells = serde_json::Map::with_capacity(10_000);
        for i in 1..10_000 {
            chain_cells.insert(format!("R{i}"), json!(format!("=R{}", i + 1)));
        }
        chain_cells.insert("R10000".to_owned(), json!("42"));
        let (s4, _, b4) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/sheets/eval")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "cells": chain_cells })).unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s4, StatusCode::OK);
        let v4: Value = serde_json::from_slice(&b4).unwrap();
        assert_eq!(v4["values"]["R1"], "#ERR: cell reference depth exceeded");
        assert_eq!(v4["errors"]["R1"], "#ERR: cell reference depth exceeded");
        assert_eq!(v4["values"]["R10000"], 42);

        // 5. Plain 127-hop cell chain (128 cells: R1 -> ... -> R128 = 42) still succeeds
        let mut ok_chain = serde_json::Map::with_capacity(128);
        for i in 1..128 {
            ok_chain.insert(format!("R{i}"), json!(format!("=R{}", i + 1)));
        }
        ok_chain.insert("R128".to_owned(), json!("42"));
        let (s5, _, b5) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/sheets/eval")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "cells": ok_chain })).unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s5, StatusCode::OK);
        let v5: Value = serde_json::from_slice(&b5).unwrap();
        assert_eq!(v5["values"]["R1"], 42);
        assert_eq!(v5["values"]["R128"], 42);
        assert_eq!(v5["errors"].as_object().unwrap().len(), 0);

        // 6. Multiplicative eval_sheet_cell x ExprParser payloads must share cumulative depth
        //    and NEVER overflow the stack or poison healthy lower/sibling cells:
        //    (a) 15 cells x 60 parens
        //    (b) 20 cells x 30 nested SUM(...)
        //    (c) 127 cells x 10 parens
        //    (d) 100 cells x 60 unary '-'
        //    (e) 127 cells x 62 parens (~17.7 KB)
        //    (f) 80 cells x SUM(range)
        let multiplicative_cases = [
            FormulaCase {
                label: "15x60_parens",
                chain_len: 15,
                mk_formula: |i| format!("={}R{}{}", "(".repeat(60), i + 1, ")".repeat(60)),
            },
            FormulaCase {
                label: "20x30_sum",
                chain_len: 20,
                mk_formula: |i| format!("={}R{}{}", "SUM(".repeat(30), i + 1, ")".repeat(30)),
            },
            FormulaCase {
                label: "127x10_parens",
                chain_len: 127,
                mk_formula: |i| format!("={}R{}{}", "(".repeat(10), i + 1, ")".repeat(10)),
            },
            FormulaCase {
                label: "100x60_unary",
                chain_len: 100,
                mk_formula: |i| format!("={}R{}", "-".repeat(60), i + 1),
            },
            FormulaCase {
                label: "127x62_parens",
                chain_len: 127,
                mk_formula: |i| format!("={}R{}{}", "(".repeat(62), i + 1, ")".repeat(62)),
            },
            FormulaCase {
                label: "80x_sum_range",
                chain_len: 80,
                mk_formula: |i| format!("=SUM(R{}:R{})", i + 1, i + 1),
            },
        ];

        for FormulaCase {
            label,
            chain_len,
            mk_formula,
        } in multiplicative_cases
        {
            let mut cells = serde_json::Map::with_capacity(chain_len + 3);
            for i in 1..=chain_len {
                cells.insert(format!("R{i}"), json!(mk_formula(i)));
            }
            let tail_key = format!("R{}", chain_len + 1);
            let penultimate_key = format!("R{chain_len}");
            cells.insert(tail_key.clone(), json!("42"));
            cells.insert("E1".to_owned(), json!("7"));
            cells.insert("E2".to_owned(), json!("=E1 * 6"));

            let (status, _, body) = send_req(
                &router,
                Request::builder()
                    .method("POST")
                    .uri("/api/sheets/eval")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({ "cells": cells })).unwrap(),
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "case {label} HTTP status");
            let val: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(
                val["values"]["R1"], "#ERR: cell reference depth exceeded",
                "case {label} R1 value"
            );
            assert_eq!(
                val["errors"]["R1"], "#ERR: cell reference depth exceeded",
                "case {label} R1 error"
            );
            assert_eq!(val["values"][&tail_key], 42, "case {label} tail {tail_key}");
            assert_eq!(
                val["values"][&penultimate_key], 42,
                "case {label} penultimate {penultimate_key} must not be memo-poisoned"
            );
            assert_eq!(val["values"]["E2"], 42, "case {label} sibling E2");
        }

        // 7. Explicit memo non-poisoning: R1 fails cumulative depth when descending into R2 -> R3,
        //    but R2 and R3 both succeed cleanly when evaluated directly at depth == 0.
        let (s7, _, b7) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/sheets/eval")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "cells": {
                            "R1": format!("={}R2{}", "(".repeat(60), ")".repeat(60)),
                            "R2": format!("={}R3{}", "(".repeat(60), ")".repeat(60)),
                            "R3": format!("={}R4{}", "(".repeat(10), ")".repeat(10)),
                            "R4": "42"
                        }
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(s7, StatusCode::OK);
        let v7: Value = serde_json::from_slice(&b7).unwrap();
        assert_eq!(v7["values"]["R1"], "#ERR: cell reference depth exceeded");
        assert_eq!(v7["errors"]["R1"], "#ERR: cell reference depth exceeded");
        assert_eq!(v7["values"]["R2"], 42);
        assert_eq!(v7["values"]["R3"], 42);
        assert_eq!(v7["values"]["R4"], 42);
        assert!(v7["errors"].get("R2").is_none());
        assert!(v7["errors"].get("R3").is_none());
    }

    #[tokio::test]
    async fn scoped_alias_overwrite_serves_latest_content_across_hash_orders_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let h_v1: String;
        let h_v2: String;

        // Boot #1: write & overwrite same.txt in both h1 < h2 and h1 > h2 orders, plus keep sibling scope.
        {
            let (state1, fs_store1, endpoint1, docs1) =
                try_persistent_app_state(dir.path()).await.unwrap();
            let router1 = create_router(state1, WebSecurity::default());

            // h1 < h2 case: "version-one" -> "version-two"
            let (s1, _, b1) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/scope/ov/store")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(
                            &json!({ "alias": "same.txt", "content": "version-one" }),
                        )
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s1, StatusCode::CREATED);
            let r1: Value = serde_json::from_slice(&b1).unwrap();
            h_v1 = r1["hash"].as_str().unwrap().to_owned();

            // Sibling scope retains version-one with identical content hash (#176 isolation).
            let (sk, _, _) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/scope/sibling/store")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(
                            &json!({ "alias": "same.txt", "content": "version-one" }),
                        )
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(sk, StatusCode::CREATED);

            let (s2, _, b2) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/scope/ov/store")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(
                            &json!({ "alias": "same.txt", "content": "version-two" }),
                        )
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s2, StatusCode::CREATED);
            let r2: Value = serde_json::from_slice(&b2).unwrap();
            h_v2 = r2["hash"].as_str().unwrap().to_owned();
            assert!(h_v1 < h_v2, "expected h1 < h2 ({h_v1} vs {h_v2})");

            let (sf, _, bf) = send_req(
                &router1,
                Request::builder()
                    .uri("/scope/ov/file/same.txt")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(sf, StatusCode::OK);
            assert_eq!(bf, b"version-two");

            let (sh2, hh2, _) = send_req(
                &router1,
                Request::builder()
                    .uri(format!("/scope/ov/hash/{h_v2}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(sh2, StatusCode::FOUND);
            assert_eq!(
                hh2.get(header::LOCATION).unwrap(),
                "/scope/ov/file/same.txt"
            );

            // Superseded hash no longer resolves in ov, but still resolves in sibling scope.
            let (sh1_old, _, _) = send_req(
                &router1,
                Request::builder()
                    .uri(format!("/scope/ov/hash/{h_v1}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(sh1_old, StatusCode::NOT_FOUND);

            // Reverse order h1 > h2: "version-two" -> "version-one"
            let (sr1, _, _) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/scope/ov-rev/store")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(
                            &json!({ "alias": "same.txt", "content": "version-two" }),
                        )
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(sr1, StatusCode::CREATED);
            let (sr2, _, _) = send_req(
                &router1,
                Request::builder()
                    .method("POST")
                    .uri("/scope/ov-rev/store")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(
                            &json!({ "alias": "same.txt", "content": "version-one" }),
                        )
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(sr2, StatusCode::CREATED);

            let (srf, _, brf) = send_req(
                &router1,
                Request::builder()
                    .uri("/scope/ov-rev/file/same.txt")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(srf, StatusCode::OK);
            assert_eq!(brf, b"version-one");

            drop(router1);
            drop(docs1);
            drop(endpoint1);
            fs_store1.shutdown().await.unwrap();
        }

        // Boot #2: full restart from disk confirms latest values persist cleanly for both orders.
        let (state2, fs_store2, endpoint2, docs2) =
            try_persistent_app_state(dir.path()).await.unwrap();
        let router2 = create_router(state2, WebSecurity::default());

        let (ov_status, _, ov_body) = send_req(
            &router2,
            Request::builder()
                .uri("/scope/ov/file/same.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(ov_status, StatusCode::OK);
        assert_eq!(ov_body, b"version-two");

        let (sh2_after, hh2_after, _) = send_req(
            &router2,
            Request::builder()
                .uri(format!("/scope/ov/hash/{h_v2}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(sh2_after, StatusCode::FOUND);
        assert_eq!(
            hh2_after.get(header::LOCATION).unwrap(),
            "/scope/ov/file/same.txt"
        );

        let (rev_status, _, rev_body) = send_req(
            &router2,
            Request::builder()
                .uri("/scope/ov-rev/file/same.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(rev_status, StatusCode::OK);
        assert_eq!(rev_body, b"version-one");

        let (sibling_status, _, sibling_body) = send_req(
            &router2,
            Request::builder()
                .uri("/scope/sibling/file/same.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(sibling_status, StatusCode::OK);
        assert_eq!(sibling_body, b"version-one");

        drop(router2);
        drop(docs2);
        drop(endpoint2);
        fs_store2.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn sheets_and_notebook_bound_eval_ops_failed_depth_and_lazy_ranges() {
        let (state, _dir) = test_app_state().await;
        let router = create_router(state, WebSecurity::default());

        let post_json = |uri: &'static str, payload: Value| {
            let router = router.clone();
            async move {
                let (status, _, body) = send_req(
                    &router,
                    Request::builder()
                        .method("POST")
                        .uri(uri)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(serde_json::to_vec(&payload).unwrap()))
                        .unwrap(),
                )
                .await;
                assert_eq!(status, StatusCode::OK, "POST {uri} HTTP status");
                serde_json::from_slice::<Value>(&body).unwrap()
            }
        };

        let assert_no_dup_eval_order = |v: &Value, label: &str| {
            let order = v["evalOrder"].as_array().unwrap();
            let uniq: BTreeSet<&str> = order.iter().filter_map(Value::as_str).collect();
            assert_eq!(
                uniq.len(),
                order.len(),
                "{label}: evalOrder must not contain duplicates"
            );
        };

        // 1. T2_3z_sum_100x50 control (cached) vs 18-byte depth-exceeded fan-in attack
        let sum_50 = vec!["A1:A1001"; 50].join(",");
        let mk_t2_cells = |z002: &str| {
            let mut cells = serde_json::Map::with_capacity(1105);
            for r in 1..=1001 {
                cells.insert(format!("A{r}"), json!("1"));
            }
            cells.insert(
                "Z000".to_owned(),
                json!(format!(
                    "=SUM({sum_50},{}Z001{})",
                    "(".repeat(60),
                    ")".repeat(60)
                )),
            );
            cells.insert(
                "Z001".to_owned(),
                json!(format!("={}Z002{}", "(".repeat(60), ")".repeat(60))),
            );
            cells.insert("Z002".to_owned(), json!(z002));
            for i in 0..100 {
                cells.insert(format!("B{i:04}"), json!("=Z000"));
            }
            cells
        };

        let ctrl_res = post_json("/api/sheets/eval", json!({ "cells": mk_t2_cells("=(1)") })).await;
        assert_eq!(ctrl_res["values"]["B0000"], 50_051);
        assert_eq!(ctrl_res["values"]["B0099"], 50_051);
        assert_eq!(ctrl_res["errors"].as_object().unwrap().len(), 0);
        assert_no_dup_eval_order(&ctrl_res, "T2_control");

        let fanin_res = post_json(
            "/api/sheets/eval",
            json!({ "cells": mk_t2_cells("=((((((((((1))))))))))") }),
        )
        .await;
        assert_eq!(
            fanin_res["values"]["B0000"],
            "#ERR: cell reference depth exceeded"
        );
        assert_eq!(
            fanin_res["values"]["B0099"],
            "#ERR: cell reference depth exceeded"
        );
        assert!(
            fanin_res["errors"].get("Z000").is_some(),
            "T2_3z_sum_100x50 Z000 exceeds depth/budget even at depth 0"
        );
        assert_eq!(fanin_res["values"]["A1"], 1);
        assert_no_dup_eval_order(&fanin_res, "T2_3z_sum_100x50");

        // 2. Decreasing-depth staircase fan-in (B00 calls Z000 at depth 60, B01 at 59, ..., B59 at 1)
        //    forces MAX_EVAL_OPS budget enforcement while literal cells still populate cleanly.
        let mut stair_cells = serde_json::Map::with_capacity(1195);
        for r in 1..=1001 {
            stair_cells.insert(format!("A{r}"), json!("1"));
        }
        let sum_15 = vec!["A1:A1001"; 15].join(",");
        stair_cells.insert("Z000".to_owned(), json!(format!("=SUM({sum_15},Z001)")));
        for i in 1..127 {
            stair_cells.insert(format!("Z{i:03}"), json!(format!("=Z{:03}", i + 1)));
        }
        stair_cells.insert("Z127".to_owned(), json!("1"));
        for i in 0..60 {
            let parens = 60 - i;
            stair_cells.insert(
                format!("B{i:02}"),
                json!(format!("={}Z000{}", "(".repeat(parens), ")".repeat(parens))),
            );
        }
        let stair_res = post_json("/api/sheets/eval", json!({ "cells": stair_cells })).await;
        assert_eq!(stair_res["values"]["A1"], 1);
        assert_eq!(stair_res["values"]["A1001"], 1);
        assert_eq!(stair_res["values"]["Z127"], 1);
        assert!(
            stair_res["errors"]
                .as_object()
                .unwrap()
                .values()
                .any(|e| e == "#ERR: evaluation budget exceeded"),
            "staircase fan-in must trigger per-request evaluation budget"
        );
        assert_no_dup_eval_order(&stair_res, "staircase_fan_in");

        // 3. C1_amp: 200 callers x 50 SUM(A1:A1001) + Z001..Z127 depth chain
        let mut amp_cells = serde_json::Map::with_capacity(1330);
        for r in 1..=1001 {
            amp_cells.insert(format!("A{r}"), json!("1"));
        }
        amp_cells.insert("Z000".to_owned(), json!(format!("=SUM({sum_50},Z001)")));
        for i in 1..127 {
            amp_cells.insert(format!("Z{i:03}"), json!(format!("=Z{:03}", i + 1)));
        }
        amp_cells.insert("Z127".to_owned(), json!("1"));
        for i in 0..200 {
            amp_cells.insert(format!("B{i:04}"), json!("=Z000"));
        }
        let amp_res = post_json("/api/sheets/eval", json!({ "cells": amp_cells })).await;
        assert_eq!(
            amp_res["values"]["B0000"],
            "#ERR: cell reference depth exceeded"
        );
        assert_eq!(
            amp_res["values"]["B0199"],
            "#ERR: cell reference depth exceeded"
        );
        assert_eq!(amp_res["values"]["A1"], 1);
        assert_no_dup_eval_order(&amp_res, "C1_amp");

        // 4. T1_arith: pure arithmetic 500 callers x 5,000 '+1' terms + depth chain
        let mut arith_cells = serde_json::Map::with_capacity(630);
        let arith_5k = vec!["1"; 5_000].join("+");
        arith_cells.insert("Z000".to_owned(), json!(format!("={arith_5k}+Z001")));
        for i in 1..127 {
            arith_cells.insert(format!("Z{i:03}"), json!(format!("=Z{:03}", i + 1)));
        }
        arith_cells.insert("Z127".to_owned(), json!("1"));
        for i in 0..500 {
            arith_cells.insert(format!("B{i:04}"), json!("=Z000"));
        }
        let arith_res = post_json("/api/sheets/eval", json!({ "cells": arith_cells })).await;
        assert_eq!(
            arith_res["values"]["B0000"],
            "#ERR: cell reference depth exceeded"
        );
        assert_eq!(
            arith_res["values"]["B0499"],
            "#ERR: cell reference depth exceeded"
        );
        assert_eq!(arith_res["values"]["Z000"], 5_001);
        assert_no_dup_eval_order(&arith_res, "T1_arith");

        // 5. Empty-sheet 500x SUM(A1:Z1001) lazy fail-fast + range boundary checks
        let mut empty_sheet = serde_json::Map::with_capacity(500);
        for i in 0..500 {
            empty_sheet.insert(format!("C{i:04}"), json!("=SUM(A1:Z1001)"));
        }
        let v_empty_sheet = post_json("/api/sheets/eval", json!({ "cells": empty_sheet })).await;
        assert_eq!(v_empty_sheet["values"]["C0000"], "#ERR: NameError: A1");
        assert_eq!(v_empty_sheet["values"]["C0499"], "#ERR: NameError: A1");

        let v_bounds = post_json(
            "/api/sheets/eval",
            json!({
                "cells": {
                    "A1": "10",
                    "X1": "=SUM(A1:Z10000)",
                    "X2": "=SUM(A1:ZZ9999)",
                    "X3": "=SUM(A1:Z1001)",
                    "E2": "=A1 * 4"
                }
            }),
        )
        .await;
        assert_eq!(v_bounds["values"]["X1"], "#ERR: SyntaxError: expected ')'");
        assert_eq!(v_bounds["values"]["X2"], "#ERR: SyntaxError: expected ')'");
        assert_eq!(v_bounds["values"]["X3"], "#ERR: NameError: A2");
        assert_eq!(v_bounds["values"]["E2"], 40);

        // 6. Empty-notebook 500x SUM(A1:Z1001) lazy fail-fast + populated-notebook op budget
        let empty_nb_cells: Vec<Value> = (0..500)
            .map(|i| {
                json!({
                    "id": format!("c{i}"),
                    "cell_type": "code",
                    "source": "SUM(A1:Z1001)"
                })
            })
            .collect();
        let v_empty_nb = post_json(
            "/api/notebook/run",
            json!({ "mode": "ipynb", "cells": empty_nb_cells }),
        )
        .await;
        assert_eq!(v_empty_nb["ok"], true);
        let nb_cells = v_empty_nb["cells"].as_array().unwrap();
        assert_eq!(nb_cells.len(), 500);
        assert_eq!(
            nb_cells[0]["outputs"][0]["evalue"],
            "NameError: name 'A1' is not defined"
        );
        assert_eq!(
            nb_cells[499]["outputs"][0]["evalue"],
            "NameError: name 'A1' is not defined"
        );

        let mut pop_nb_cells: Vec<Value> = (1..=1001)
            .map(|r| {
                json!({
                    "id": format!("init_{r}"),
                    "cell_type": "code",
                    "source": format!("A{r} = 1")
                })
            })
            .collect();
        for i in 0..150 {
            pop_nb_cells.push(json!({
                "id": format!("sum_{i}"),
                "cell_type": "code",
                "source": "SUM(A1:A1001)"
            }));
        }
        let v_pop_nb = post_json(
            "/api/notebook/run",
            json!({ "mode": "ipynb", "cells": pop_nb_cells }),
        )
        .await;
        let pop_out = v_pop_nb["cells"].as_array().unwrap();
        assert_eq!(pop_out[1001]["outputs"][0]["data"]["text/plain"], "1001");
        assert_eq!(
            pop_out.last().unwrap()["outputs"][0]["evalue"],
            "evaluation budget exceeded"
        );

        // 7. Diamond DAG (R1..R60) + non-budget-exhausting 200-cell chain tail verification
        let mut diamond = serde_json::Map::with_capacity(60);
        for i in 1..60 {
            diamond.insert(format!("R{i}"), json!(format!("=R{}+R{}", i + 1, i + 1)));
        }
        diamond.insert("R60".to_owned(), json!("1"));
        let v_diamond = post_json("/api/sheets/eval", json!({ "cells": diamond })).await;
        assert_eq!(v_diamond["errors"].as_object().unwrap().len(), 0);
        assert_eq!(v_diamond["values"]["R1"].as_f64(), Some(2.0_f64.powi(59)));

        let mut chain_200 = serde_json::Map::with_capacity(200);
        for i in 1..200 {
            chain_200.insert(format!("R{i}"), json!(format!("=R{}", i + 1)));
        }
        chain_200.insert("R200".to_owned(), json!("42"));
        let v_chain_200 = post_json("/api/sheets/eval", json!({ "cells": chain_200 })).await;
        assert_eq!(
            v_chain_200["values"]["R1"],
            "#ERR: cell reference depth exceeded"
        );
        assert_eq!(v_chain_200["values"]["R199"], 42);
        assert_eq!(v_chain_200["values"]["R200"], 42);
    }

    #[tokio::test]
    async fn sheets_and_notebook_prevent_dup_id_nameerror_fanout_and_trim_bypass() {
        let (state, _dir) = test_app_state().await;
        let router = create_router(state, WebSecurity::default());

        let post_raw = |uri: &'static str, payload: Value| {
            let router = router.clone();
            async move {
                let (status, headers, body) = send_req(
                    &router,
                    Request::builder()
                        .method("POST")
                        .uri(uri)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(serde_json::to_vec(&payload).unwrap()))
                        .unwrap(),
                )
                .await;
                assert_eq!(status, StatusCode::OK, "POST {uri} HTTP status");
                assert_eq!(
                    headers
                        .get(header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok()),
                    Some("application/json"),
                    "POST {uri} content-type must be application/json"
                );
                let len = body.len();
                let val = serde_json::from_slice::<Value>(&body).unwrap();
                (len, val)
            }
        };

        // 1a. Duplicate cell.id in ipynb mode (1,000 stubs + 20 KB '<'):
        //     must execute & emit by position with strictly linear response size (NOT 120 MB).
        let big_lt = "<".repeat(20_000);
        let mut dup_code_cells: Vec<Value> = (0..1_000)
            .map(|_| json!({ "id": "x", "cell_type": "code", "source": "" }))
            .collect();
        dup_code_cells.push(json!({ "id": "x", "cell_type": "code", "source": big_lt }));

        let (ipynb_len, v_ipynb) = post_raw(
            "/api/notebook/run",
            json!({ "mode": "ipynb", "cells": dup_code_cells }),
        )
        .await;
        assert_eq!(v_ipynb["ok"], true);
        assert!(
            ipynb_len < 1_000_000,
            "ipynb duplicate-id response must stay linear (< 1 MB), got {ipynb_len} B"
        );
        let ipynb_cells = v_ipynb["cells"].as_array().unwrap();
        assert_eq!(ipynb_cells.len(), 1_001);
        let big_matches = ipynb_cells
            .iter()
            .filter(|c| c["source"].as_str().unwrap_or("").len() == 20_000)
            .count();
        assert_eq!(
            big_matches, 1,
            "20 KB payload must appear exactly once in ipynb"
        );

        // 1b. Duplicate cell.id in roclet mode (1,000 stubs + 20 KB '<'):
        //     must deduplicate by unique id so the tail cell is emitted once.
        let (roclet_len, v_roclet) = post_raw(
            "/api/notebook/run",
            json!({ "mode": "roclet", "cells": dup_code_cells }),
        )
        .await;
        assert_eq!(v_roclet["ok"], true);
        assert!(
            roclet_len < 250_000,
            "roclet duplicate-id response must stay linear (< 250 KB), got {roclet_len} B"
        );
        let roclet_cells = v_roclet["cells"].as_array().unwrap();
        assert_eq!(roclet_cells.len(), 1);
        assert_eq!(roclet_cells[0]["source"].as_str().unwrap().len(), 20_000);
        let roclet_ipynb: Value =
            serde_json::from_str(v_roclet["exports"]["ipynb"].as_str().unwrap()).unwrap();
        assert_eq!(roclet_ipynb["cells"].as_array().unwrap().len(), 1);

        // 1c. Duplicate cell.id markdown cells (500 stubs + 10 KB '"') in both roclet & ipynb.
        let big_quote = "\"".repeat(10_000);
        let mut dup_md_cells: Vec<Value> = (0..500)
            .map(|_| json!({ "id": "m", "cell_type": "markdown", "source": "" }))
            .collect();
        dup_md_cells.push(json!({ "id": "m", "cell_type": "markdown", "source": big_quote }));

        let (md_roclet_len, v_md_roclet) = post_raw(
            "/api/notebook/run",
            json!({ "mode": "roclet", "cells": dup_md_cells }),
        )
        .await;
        assert!(
            md_roclet_len < 250_000,
            "roclet markdown duplicate-id response must stay < 250 KB, got {md_roclet_len} B"
        );
        assert_eq!(v_md_roclet["cells"].as_array().unwrap().len(), 1);

        let (md_ipynb_len, v_md_ipynb) = post_raw(
            "/api/notebook/run",
            json!({ "mode": "ipynb", "cells": dup_md_cells }),
        )
        .await;
        assert!(
            md_ipynb_len < 300_000,
            "ipynb markdown duplicate-id response must stay < 300 KB, got {md_ipynb_len} B"
        );
        assert_eq!(v_md_ipynb["cells"].as_array().unwrap().len(), 501);
        assert_eq!(
            v_md_ipynb["cells"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| c["source"].as_str().unwrap_or("").len() == 10_000)
                .count(),
            1
        );

        // 1d. Duplicate cyclic deps edges in roclet mode must deduplicate cycleNodes.
        let (_, v_dup_cyc) = post_raw(
            "/api/notebook/run",
            json!({
                "mode": "roclet",
                "cells": [
                    { "id": "c1", "cell_type": "code", "source": "a = 1", "deps": vec!["c1"; 200] }
                ]
            }),
        )
        .await;
        assert_eq!(v_dup_cyc["cycleDetected"], true);
        assert_eq!(v_dup_cyc["cycleNodes"], json!(["c1"]));

        // 2a. Cached NameError fan-out with 50 KB unknown identifier + 1,500 callers:
        //     error must truncate to 64 chars + "..." (<= 100 B) and response stay < 500 KB (NOT 150 MB).
        let ident_50k = "A".repeat(50_000);
        let expected_trunc = format!("#ERR: NameError: {}...", "A".repeat(64));
        assert!(expected_trunc.len() <= 100);

        let mut ne_cells = serde_json::Map::with_capacity(1_501);
        ne_cells.insert("Z".to_owned(), json!(format!("={ident_50k}")));
        for i in 0..1_500 {
            ne_cells.insert(format!("B{i:04}"), json!("=Z"));
        }
        let (ne_len, v_ne) = post_raw("/api/sheets/eval", json!({ "cells": ne_cells })).await;
        assert!(
            ne_len < 500_000,
            "NameError fan-out response must stay < 500 KB, got {ne_len} B"
        );
        assert_eq!(v_ne["values"]["Z"], expected_trunc);
        assert_eq!(v_ne["values"]["B0000"], expected_trunc);
        assert_eq!(v_ne["values"]["B1499"], expected_trunc);
        assert_eq!(v_ne["errors"]["B1499"], expected_trunc);

        // 2b. Cached NameError fan-out with 50 KB unknown function call + 1,500 callers.
        let mut fn_ne_cells = serde_json::Map::with_capacity(1_501);
        fn_ne_cells.insert("Z".to_owned(), json!(format!("={ident_50k}()")));
        for i in 0..1_500 {
            fn_ne_cells.insert(format!("B{i:04}"), json!("=Z"));
        }
        let (fn_ne_len, v_fn_ne) =
            post_raw("/api/sheets/eval", json!({ "cells": fn_ne_cells })).await;
        assert!(
            fn_ne_len < 500_000,
            "unknown-function NameError fan-out response must stay < 500 KB, got {fn_ne_len} B"
        );
        assert_eq!(v_fn_ne["values"]["Z"], expected_trunc);
        assert_eq!(v_fn_ne["values"]["B1499"], expected_trunc);

        // 2c. Notebook NameError truncates 50 KB unknown ident, preserves <= 64-char idents verbatim,
        //     and truncates > 64-char multi-byte UTF-8 cell IDs cleanly on a char boundary.
        let exact_64 = "X".repeat(64);
        let utf8_70 = "é".repeat(70);
        let (_, v_nb_ne) = post_raw(
            "/api/notebook/run",
            json!({
                "mode": "ipynb",
                "cells": [
                    { "id": "long_var", "cell_type": "code", "source": ident_50k },
                    { "id": "short_var", "cell_type": "code", "source": "MISSING" },
                    { "id": "exact_64", "cell_type": "code", "source": exact_64 },
                    { "id": utf8_70, "cell_type": "code", "source": "1 / 0" }
                ]
            }),
        )
        .await;
        let nb_ne_cells = v_nb_ne["cells"].as_array().unwrap();
        assert_eq!(
            nb_ne_cells[0]["outputs"][0]["evalue"],
            format!("NameError: name '{}...' is not defined", "A".repeat(64))
        );
        assert_eq!(
            nb_ne_cells[1]["outputs"][0]["evalue"],
            "NameError: name 'MISSING' is not defined"
        );
        assert_eq!(
            nb_ne_cells[2]["outputs"][0]["evalue"],
            format!("NameError: name '{}' is not defined", "X".repeat(64))
        );
        assert_eq!(
            nb_ne_cells[3]["outputs"][0]["traceback"][1],
            format!("  Cell {}..., line 1", "é".repeat(64))
        );

        // 2d. Normal short sheets identifiers (<= 64 chars) remain verbatim.
        let (_, v_short) = post_raw(
            "/api/sheets/eval",
            json!({
                "cells": {
                    "S1": "=MISSING",
                    "S2": "=AVG(1)",
                    "S3": "=A4294966295",
                    "S4": format!("={}", "Y".repeat(64))
                }
            }),
        )
        .await;
        assert_eq!(v_short["values"]["S1"], "#ERR: NameError: MISSING");
        assert_eq!(v_short["values"]["S2"], "#ERR: NameError: AVG");
        assert_eq!(v_short["values"]["S3"], "#ERR: NameError: A4294966295");
        assert_eq!(
            v_short["values"]["S4"],
            format!("#ERR: NameError: {}", "Y".repeat(64))
        );

        // 3. Pre-`=` / post-formula whitespace staircase (1 MB ASCII & UTF-8 \u{2003} outside `=`):
        //    pre-trimming once in raw_index keeps repeated depth retries strictly O(1).
        for (label, pad_char, pad_count) in [
            ("ascii_1mb", ' ', 500_000usize),
            ("emspace_utf8", '\u{2003}', 200_000usize),
        ] {
            let pad: String = std::iter::repeat_n(pad_char, pad_count).collect();
            let mut ws_cells = serde_json::Map::with_capacity(260);
            ws_cells.insert("Z000".to_owned(), json!(format!("{pad}=Z001{pad}")));
            for i in 1..127 {
                ws_cells.insert(format!("Z{i:03}"), json!(format!("=Z{:03}", i + 1)));
            }
            ws_cells.insert("Z127".to_owned(), json!("1"));
            for i in 0..126 {
                let target = if i == 125 {
                    "Z000".to_owned()
                } else {
                    format!("C{:03}", i + 1)
                };
                ws_cells.insert(format!("C{i:03}"), json!(format!("={target}")));
            }
            let started = std::time::Instant::now();
            let (_, v_ws) = post_raw("/api/sheets/eval", json!({ "cells": ws_cells })).await;
            let elapsed = started.elapsed();
            assert!(
                elapsed < std::time::Duration::from_secs(2),
                "{label} pre-trimmed staircase took {elapsed:?} (>= 2s)"
            );
            assert_eq!(v_ws["values"]["Z000"], 1, "{label} Z000 value");
            assert_eq!(
                v_ws["values"]["C000"], "#ERR: cell reference depth exceeded",
                "{label} C000 depth exceeded"
            );
            let order = v_ws["evalOrder"].as_array().unwrap();
            let uniq: BTreeSet<&str> = order.iter().filter_map(Value::as_str).collect();
            assert_eq!(
                uniq.len(),
                order.len(),
                "{label} evalOrder must not contain duplicates"
            );
        }
    }

    #[tokio::test]
    async fn scoped_fs_canonicalization_rejects_arbitrary_and_dangling_symlinks_and_has_no_fabricated_fallback()
     {
        // 1. Unconfigured root: localFiles is empty and /api/files/read fails closed (no fabricated notes.md!)
        let (unconfigured_state, _dir1) = test_app_state().await;
        let unconfigured_router = create_router(unconfigured_state, WebSecurity::default());

        let (s, _, b) = send_req(
            &unconfigured_router,
            Request::builder()
                .uri("/api/files/list?grant=client.file.read")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let list_json: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(list_json["localFiles"].as_array().unwrap().len(), 0);
        assert_eq!(list_json["localGranted"], false);

        let (s, _, b) = send_req(
            &unconfigured_router,
            Request::builder()
                .uri("/api/files/read?path=notes.md&grant=client.file.read")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let err_json: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(err_json["error"], "scoped_fs_unconfigured");

        // 2. Configured root with real files, in-root symlink, arbitrary outside symlink,
        //    dangling symlink, and escaping directory symlink
        let work = tempfile::tempdir().unwrap();
        let root = work.path().join("scoped");
        let outside_dir = work.path().join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();
        std::fs::write(root.join("notes.md"), "Real scoped note\n").unwrap();
        std::fs::write(outside_dir.join("secret.txt"), "TOP-SECRET\n").unwrap();

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("notes.md"), root.join("in-root-link")).unwrap();
            std::os::unix::fs::symlink(
                outside_dir.join("secret.txt"),
                root.join("arbitrary-escape-symlink"),
            )
            .unwrap();
            std::os::unix::fs::symlink(
                work.path().join("nonexistent-target.txt"),
                root.join("dangling-escape-symlink"),
            )
            .unwrap();
            std::os::unix::fs::symlink(&outside_dir, root.join("dir-escape")).unwrap();
        }

        let (mut scoped_state, _dir2) = test_app_state().await;
        scoped_state.default_home =
            Arc::new(DefaultHomeState::new().with_scoped_fs_root(root.clone()));
        let scoped_router = create_router(scoped_state, WebSecurity::default());

        let (s, _, b) = send_req(
            &scoped_router,
            Request::builder()
                .uri("/api/files/read?path=notes.md&grant=client.file.read")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let ok_note: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(ok_note["content"], "Real scoped note\n");

        #[cfg(unix)]
        {
            let (s, _, b) = send_req(
                &scoped_router,
                Request::builder()
                    .uri("/api/files/read?path=in-root-link&grant=client.file.read")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let ok_link: Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(ok_link["content"], "Real scoped note\n");

            for bad in [
                "arbitrary-escape-symlink",
                "dangling-escape-symlink",
                "dir-escape/secret.txt",
            ] {
                let (s, _, b) = send_req(
                    &scoped_router,
                    Request::builder()
                        .uri(format!("/api/files/read?path={bad}&grant=client.file.read"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await;
                assert_eq!(s, StatusCode::FORBIDDEN, "expected 403 for {bad}");
                let j: Value = serde_json::from_slice(&b).unwrap();
                assert_eq!(j["error"], "path_traversal_refused");
            }
        }
    }

    #[tokio::test]
    async fn recommendations_and_sidebar_are_dynamic_and_store_backed() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(DEFAULT_HOME_STORE_FILE_NAME);

        // 1. Fresh persistent store starts with ZERO hardcoded fixture recommendations
        {
            let (mut state, _d) = test_app_state().await;
            state.default_home =
                Arc::new(DefaultHomeState::open(db_path.clone(), None).await.unwrap());
            let router = create_router(state, WebSecurity::default());

            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .uri("/api/recommendations?viewer=bob")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let empty_res: Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(empty_res["envelopes"].as_array().unwrap().len(), 0);
            assert_eq!(empty_res["items"].as_array().unwrap().len(), 0);

            // 2. Ingest dynamic edges exercising read-authority, subject scoping, self-exclusion,
            //    TTL/expiry, k-anonymity, opt-out, and <=20% top-1% popularity cap.
            let payload = json!({
                "edges": [
                    { "subject_id": "doc-a", "object_id": "doc-a", "title": "Self", "signal": "cooccur", "is_public": true, "age_hours": 1, "cohort_k": 10 },
                    { "subject_id": "doc-a", "object_id": "priv-1", "title": "Private", "signal": "cooccur", "readable_by": ["alice"], "is_public": false, "age_hours": 1, "cohort_k": 10 },
                    { "subject_id": "doc-a", "object_id": "exp-1", "title": "Expired", "signal": "cooccur", "is_public": true, "age_hours": 72, "cohort_k": 10 },
                    { "subject_id": "doc-a", "object_id": "exp-ts", "title": "ExpiredTs", "signal": "cooccur", "is_public": true, "age_hours": 1, "expires_at_ms": 1000, "cohort_k": 10 },
                    { "subject_id": "doc-a", "object_id": "low-k", "title": "LowK", "signal": "similar-user", "is_public": true, "age_hours": 1, "cohort_k": 3 },
                    { "subject_id": "doc-a", "object_id": "sim-ok", "title": "SimOK", "signal": "similar-user", "is_public": true, "age_hours": 2, "cohort_k": 8, "score": 0.9 },
                    { "subject_id": "doc-a", "object_id": "co-1", "title": "Co1", "signal": "cooccur", "is_public": true, "age_hours": 2, "cohort_k": 12, "score": 0.8 },
                    { "subject_id": "doc-a", "object_id": "co-2", "title": "Co2", "signal": "cooccur", "is_public": true, "age_hours": 2, "cohort_k": 12, "score": 0.7 },
                    { "subject_id": "doc-a", "object_id": "co-3", "title": "Co3", "signal": "cooccur", "is_public": true, "age_hours": 2, "cohort_k": 12, "score": 0.6 },
                    { "subject_id": "doc-a", "object_id": "top-a", "title": "TopA", "signal": "cooccur", "is_public": true, "age_hours": 1, "cohort_k": 50, "top1_pct": true, "score": 0.99 },
                    { "subject_id": "doc-a", "object_id": "top-b", "title": "TopB", "signal": "cooccur", "is_public": true, "age_hours": 1, "cohort_k": 45, "top1_pct": true, "score": 0.95 }
                ]
            });
            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .method("POST")
                    .uri("/api/recommendations/edges")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(serde_json::to_vec(&payload).unwrap()))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::CREATED);
            let ing: Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(ing["count"], 11);

            // Outsider: sees 4 normal + 1 top1 = 5 items (<= 20% top1), no self, no priv-1, no expired, no low-k
            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .uri("/api/recommendations?subject=doc-a&viewer=outsider&opt_out=false&now_ms=5000")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let out_res: Value = serde_json::from_slice(&b).unwrap();
            let out_ids: Vec<&str> = out_res["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|i| i["object_id"].as_str())
                .collect();
            assert!(!out_ids.contains(&"doc-a"));
            assert!(!out_ids.contains(&"priv-1"));
            assert!(!out_ids.contains(&"exp-1"));
            assert!(!out_ids.contains(&"exp-ts"));
            assert!(!out_ids.contains(&"low-k"));
            assert!(out_ids.contains(&"sim-ok"));
            let top1_count = out_res["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|i| i["top1_pct"] == true)
                .count();
            assert_eq!(top1_count, 1);
            assert_eq!(out_ids.len(), 5);

            // Alice (authorized reader) DOES see priv-1
            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .uri("/api/recommendations?subject=doc-a&viewer=alice&opt_out=true&now_ms=5000")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let alice_res: Value = serde_json::from_slice(&b).unwrap();
            let alice_ids: Vec<&str> = alice_res["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|i| i["object_id"].as_str())
                .collect();
            assert!(alice_ids.contains(&"priv-1"));
            assert!(
                !alice_ids.contains(&"sim-ok"),
                "opt_out=true must exclude similar-user"
            );

            // Dynamic sidebar reflects new stream post
            let (s, _, _) = send_req(
                &router,
                Request::builder()
                    .method("POST")
                    .uri("/api/stream/post")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::ACCEPT, "application/json")
                    .body(Body::from(
                        r#"{"kind":"chat","author":"zoe","body":"dynamic-sidebar-marker"}"#,
                    ))
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::CREATED);

            let (s, _, b) = send_req(
                &router,
                Request::builder()
                    .uri("/api/home/sidebar?viewer=alice")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let sb: Value = serde_json::from_slice(&b).unwrap();
            let act_text = serde_json::to_string(&sb["activity"]).unwrap();
            assert!(act_text.contains("dynamic-sidebar-marker"));
        }

        // 3. Reopen from disk and confirm ingested recommendation edges survived restart!
        {
            let (mut state2, _d2) = test_app_state().await;
            state2.default_home = Arc::new(DefaultHomeState::open(db_path, None).await.unwrap());
            let router2 = create_router(state2, WebSecurity::default());
            let (s, _, b) = send_req(
                &router2,
                Request::builder()
                    .uri("/api/recommendations?subject=doc-a&viewer=alice&now_ms=5000")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK);
            let after_restart: Value = serde_json::from_slice(&b).unwrap();
            let ids: Vec<&str> = after_restart["envelopes"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|e| e["object_id"].as_str())
                .collect();
            assert!(ids.contains(&"priv-1"));
            assert!(ids.contains(&"co-1"));
        }
    }

    #[tokio::test]
    async fn recommendations_enforce_unconditional_self_edge_exclusion_and_top1_cap_across_all_surfaces()
     {
        let (state, _dir) = test_app_state().await;
        let router = create_router(state, WebSecurity::default());

        // Ingest 1 self-edge + 4 normal public edges + 3 top1_pct public edges
        let payload = json!({
            "edges": [
                { "subject_id": "self-doc-99", "object_id": "self-doc-99", "title": "Self Reco Leak", "signal": "cooccur", "is_public": true, "age_hours": 1, "cohort_k": 10, "score": 0.99 },
                { "subject_id": "self-doc-99", "object_id": "n1", "title": "Normal One", "signal": "cooccur", "is_public": true, "age_hours": 1, "cohort_k": 12, "score": 0.80 },
                { "subject_id": "self-doc-99", "object_id": "n2", "title": "Normal Two", "signal": "cooccur", "is_public": true, "age_hours": 1, "cohort_k": 12, "score": 0.75 },
                { "subject_id": "self-doc-99", "object_id": "n3", "title": "Normal Three", "signal": "cooccur", "is_public": true, "age_hours": 1, "cohort_k": 12, "score": 0.70 },
                { "subject_id": "self-doc-99", "object_id": "n4", "title": "Normal Four", "signal": "cooccur", "is_public": true, "age_hours": 1, "cohort_k": 12, "score": 0.65 },
                { "subject_id": "self-doc-99", "object_id": "t1", "title": "Top1 First", "signal": "cooccur", "is_public": true, "age_hours": 1, "cohort_k": 50, "top1_pct": true, "score": 0.98 },
                { "subject_id": "self-doc-99", "object_id": "t2", "title": "Top1 Second", "signal": "cooccur", "is_public": true, "age_hours": 1, "cohort_k": 50, "top1_pct": true, "score": 0.97 },
                { "subject_id": "self-doc-99", "object_id": "t3", "title": "Top1 Third", "signal": "cooccur", "is_public": true, "age_hours": 1, "cohort_k": 50, "top1_pct": true, "score": 0.96 }
            ]
        });
        let (s, _, _) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/recommendations/edges")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&payload).unwrap()))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);

        // 1. Unscoped GET /api/recommendations?viewer=outsider:
        //    - self-doc-99 MUST be excluded from items, envelopes, and sidebar.recommendations
        //    - top1_pct MUST be capped to 1/5 (<= 20%): t1 kept, t2 & t3 excluded across ALL outputs
        for uri in [
            "/api/recommendations?viewer=outsider",
            "/api/recommendations?viewer=outsider&subject=self-doc-99",
        ] {
            let (s, _, b) = send_req(
                &router,
                Request::builder().uri(uri).body(Body::empty()).unwrap(),
            )
            .await;
            assert_eq!(s, StatusCode::OK, "expected 200 for {uri}");
            let res: Value = serde_json::from_slice(&b).unwrap();

            let item_ids: Vec<&str> = res["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|x| x["object_id"].as_str())
                .collect();
            assert_eq!(item_ids.len(), 5, "items len for {uri}");
            assert!(
                !item_ids.contains(&"self-doc-99"),
                "self-edge in items for {uri}"
            );
            assert!(
                item_ids.contains(&"t1"),
                "highest-scored top1 missing in items for {uri}"
            );
            assert!(
                !item_ids.contains(&"t2"),
                "excess top1 t2 in items for {uri}"
            );
            assert!(
                !item_ids.contains(&"t3"),
                "excess top1 t3 in items for {uri}"
            );
            let top1_items = res["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|x| x["top1_pct"] == true)
                .count();
            assert_eq!(top1_items, 1, "top1 count in items for {uri}");

            let env_ids: Vec<&str> = res["envelopes"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|x| x["object_id"].as_str())
                .collect();
            assert_eq!(env_ids.len(), 5, "envelopes len for {uri}");
            assert!(
                !env_ids.contains(&"self-doc-99"),
                "self-edge in envelopes for {uri}"
            );
            assert!(env_ids.contains(&"t1"), "t1 missing in envelopes for {uri}");
            assert!(
                !env_ids.contains(&"t2"),
                "excess top1 t2 in envelopes for {uri}"
            );
            assert!(
                !env_ids.contains(&"t3"),
                "excess top1 t3 in envelopes for {uri}"
            );

            // Monotonic ascending envelope version order preserved
            let versions: Vec<u64> = res["envelopes"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|x| x["version"].as_u64())
                .collect();
            assert!(
                versions.windows(2).all(|w| w[0] < w[1]),
                "ascending versions for {uri}"
            );

            let sb_ids: Vec<&str> = res["sidebar"]["recommendations"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|x| x["object_id"].as_str())
                .collect();
            assert_eq!(
                sb_ids, env_ids,
                "sidebar.recommendations must match capped envelopes for {uri}"
            );
        }

        // 2. GET /api/home/sidebar?viewer=outsider
        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .uri("/api/home/sidebar?viewer=outsider")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let sb: Value = serde_json::from_slice(&b).unwrap();
        let sb_rec_ids: Vec<&str> = sb["recommendations"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x["object_id"].as_str())
            .collect();
        assert_eq!(sb_rec_ids.len(), 5);
        assert!(!sb_rec_ids.contains(&"self-doc-99"));
        assert!(sb_rec_ids.contains(&"t1"));
        assert!(!sb_rec_ids.contains(&"t2"));
        assert!(!sb_rec_ids.contains(&"t3"));

        // 3. SSR GET / (#region-discover)
        let (s, _, b) = send_req(
            &router,
            Request::builder().uri("/").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let html = String::from_utf8(b).unwrap();
        for expected in [
            "data-reco-id=\"n1\"",
            "data-reco-id=\"n2\"",
            "data-reco-id=\"n3\"",
            "data-reco-id=\"n4\"",
            "data-reco-id=\"t1\"",
        ] {
            assert!(html.contains(expected), "SSR GET / missing {expected}");
        }
        for forbidden in [
            "data-reco-id=\"self-doc-99\"",
            "data-reco-id=\"t2\"",
            "data-reco-id=\"t3\"",
        ] {
            assert!(!html.contains(forbidden), "SSR GET / leaked {forbidden}");
        }
    }

    #[tokio::test]
    async fn canonical_routes_labels_and_legacy_compat_aliases_work() {
        let (state, dir) = test_app_state().await;
        let router = create_router(state, WebSecurity::default());

        // 1. Home HTML emits canonical links and stream-kind options (no /phpbb/ or /obsidian/ links)
        let (status, _, bytes) = send_req(
            &router,
            Request::builder().uri("/").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let home_html = String::from_utf8(bytes).unwrap();
        assert!(home_html.contains("href=\"/vault/editor\""));
        assert!(home_html.contains("href=\"/forums/board/general\""));
        assert!(home_html.contains("<option value=\"forums\">forums</option>"));
        assert!(home_html.contains("<option value=\"microblog\">microblog</option>"));
        assert!(!home_html.contains("href=\"/obsidian/editor\""));
        assert!(!home_html.contains("href=\"/phpbb/board/general\""));
        assert!(!home_html.contains("<option value=\"phpbb\">"));
        assert!(!home_html.contains("<option value=\"tweet\">"));

        // 2. Stream API accepts canonical kinds AND legacy compat kinds
        for (kind, body_text) in [
            ("forums", "canonical forum post"),
            ("microblog", "canonical microblog post"),
            ("vault", "canonical vault post"),
            ("photo-feed", "canonical photo-feed post"),
            ("issue-board", "canonical issue-board post"),
            ("phpbb", "legacy phpbb compat post"),
            ("tweet", "legacy tweet compat post"),
        ] {
            let payload = serde_json::json!({
                "kind": kind,
                "author": "alice",
                "body": body_text,
            })
            .to_string();
            let (st, _, resp_bytes) = send_req(
                &router,
                Request::builder()
                    .method("POST")
                    .uri("/api/stream/post")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::ACCEPT, "application/json")
                    .body(Body::from(payload))
                    .unwrap(),
            )
            .await;
            assert_eq!(st, StatusCode::CREATED, "stream post failed for kind={kind}");
            let parsed: Value = serde_json::from_slice(&resp_bytes).unwrap();
            assert_eq!(parsed["entry"]["kind"], kind);
        }

        // 3. Canonical /forums/board/general HTML emits /forums/* links and /api/forums/topic form;
        //    legacy /phpbb/board/general alias stays functional.
        let (st, _, b) = send_req(
            &router,
            Request::builder()
                .uri("/forums/board/general")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let forums_html = String::from_utf8(b).unwrap();
        assert!(forums_html.contains("href=\"/forums/board/general\""));
        assert!(forums_html.contains("action=\"/api/forums/topic\""));
        assert!(!forums_html.contains("/phpbb/"));
        assert!(!forums_html.contains("/api/phpbb/"));

        let (st_legacy, _, _) = send_req(
            &router,
            Request::builder()
                .uri("/phpbb/board/general")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(st_legacy, StatusCode::OK);

        // 4. Canonical /api/forums/* and legacy /api/phpbb/* share state and freshness tokens.
        let (st, _, _) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/forums/board")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({ "id": "dev", "name": "Development" }).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        let (st, _, _) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/forums/topic")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "object_id": "topic-canon-1",
                        "board": "dev",
                        "author": "alice",
                        "title": "Canonical Forums",
                        "body": "Hello from /api/forums/topic"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        // Reply via canonical /api/forums/post, read via canonical /api/forums/view AND legacy /api/phpbb/view
        let (st, _, _) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/forums/post")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "topic_id": "topic-canon-1",
                        "object_id": "post-canon-1",
                        "author": "bob",
                        "body": "Canonical reply"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        let (st, _, view_bytes) = send_req(
            &router,
            Request::builder()
                .uri("/api/forums/view?topic_id=topic-canon-1")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let view_json: Value = serde_json::from_slice(&view_bytes).unwrap();
        let tok = view_json["freshness_token"].clone();
        assert_eq!(tok["view_id"], "forums:topic-canon-1");

        // Poll via both canonical /api/forums/poll and legacy /api/phpbb/poll
        for poll_uri in ["/api/forums/poll", "/api/phpbb/poll"] {
            let (pst, _, pb) = send_req(
                &router,
                Request::builder()
                    .method("POST")
                    .uri(poll_uri)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(serde_json::json!({ "token": tok }).to_string()))
                    .unwrap(),
            )
            .await;
            assert_eq!(pst, StatusCode::OK);
            let pjson: Value = serde_json::from_slice(&pb).unwrap();
            assert_eq!(pjson["status"], "nothing-new");
        }

        // Theme get/post on canonical /api/forums/theme
        let (st, _, _) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/forums/theme")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({ "name": "slate", "board": "dev" }).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let (st, _, _) = send_req(
            &router,
            Request::builder()
                .uri("/api/forums/theme?name=slate")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        // 5. Vault editor emits canonical fetch('/api/vault/notes/...'), and /api/vault/* & /api/obsidian/* interoperate.
        let (st, _, vault_html_bytes) = send_req(
            &router,
            Request::builder()
                .uri("/vault/editor?doc=canon-note")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let vault_html = String::from_utf8(vault_html_bytes).unwrap();
        assert!(vault_html.contains("fetch('/api/vault/notes/'"));
        assert!(!vault_html.contains("/api/obsidian/notes/"));

        let (st, _, _) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/vault/notes/canon-note")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({ "content": "Hello [[target]]", "owner": "alice" }).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        // Legacy /api/obsidian/notes/{id} reads the note saved via /api/vault/notes/{id}
        let (st, _, note_bytes) = send_req(
            &router,
            Request::builder()
                .uri("/api/obsidian/notes/canon-note?actor=alice")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let note_json: Value = serde_json::from_slice(&note_bytes).unwrap();
        assert_eq!(note_json["content"], "Hello [[target]]");

        // 6. Interchange export defaults profile to "vault" and still accepts "obsidian" alias.
        let default_exp = dir.path().join("interchange-default");
        std::fs::create_dir_all(&default_exp).unwrap();
        let (st, _, exp_bytes) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/interchange/export")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "actor": "alice",
                        "out_dir": default_exp.to_str().unwrap()
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let exp_json: Value = serde_json::from_slice(&exp_bytes).unwrap();
        assert_eq!(exp_json["manifest"]["profile"], "vault");

        let legacy_exp = dir.path().join("interchange-obsidian");
        std::fs::create_dir_all(&legacy_exp).unwrap();
        let (st, _, legacy_exp_bytes) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/interchange/export")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "actor": "alice",
                        "out_dir": legacy_exp.to_str().unwrap(),
                        "profile": "obsidian"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let legacy_exp_json: Value = serde_json::from_slice(&legacy_exp_bytes).unwrap();
        assert_eq!(legacy_exp_json["manifest"]["profile"], "obsidian");

        // 7. Microblog & Photo Feed canonical routes work with canonical defaults & compat aliases.
        let (st, _, _) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/microblog/post")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({ "author": "alice", "body": "Hello #microblog" }).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let (st, _, tl_bytes) = send_req(
            &router,
            Request::builder()
                .uri("/api/microblog/timeline")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let tl_json: Value = serde_json::from_slice(&tl_bytes).unwrap();
        assert_eq!(tl_json["freshness_token"]["view_id"], "microblog:timeline");
        let (st, _, poll_bytes) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/twitter/poll")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({ "token": tl_json["freshness_token"] }).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let poll_json: Value = serde_json::from_slice(&poll_bytes).unwrap();
        assert_eq!(poll_json["mode"], "nothing-new");

        let (st, _, post_bytes) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/photo-feed/feed")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({ "id": "pf-1", "author": "alice", "caption": "Sunrise" })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let _post_json: Value = serde_json::from_slice(&post_bytes).unwrap();
        let (st, _, reply_bytes) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/photo-feed/feed/reply")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({ "post_id": "pf-1", "author": "bob", "body": "Nice shot" })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let reply_json: Value = serde_json::from_slice(&reply_bytes).unwrap();
        assert_eq!(reply_json["reply"]["source_app"], "photo-feed");
    }
}
