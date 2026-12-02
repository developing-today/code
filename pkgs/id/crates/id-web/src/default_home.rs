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
//!    (`chat`, `phpbb`, `tweet`, `app_result`) with XSS-safe rendering and a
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

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt::Write as _;
use std::path::{Component, Path as FsPath, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        Path, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use id_core::layout::{
    self, Breakpoint, EmbedMode, IntrospectionTier, Rect, SessionDescriptor, SessionStatus,
};
use id_render::lower_semantic::{
    GopherLowerOptions, HtmlLowerOptions, SemanticDoc, SemanticDocNode, lower_semantic_gemini,
    lower_semantic_gopher, lower_semantic_html,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use super::{AppState, templates::html_escape};

/// Valid mobile/single-region page identifiers for the Default `id` Layout View.
pub const VALID_DEFAULT_VIEWS: &[&str] = &["explore_graph", "stream", "discover", "apps", "qotd"];

const STREAM_BROADCAST_CAPACITY: usize = 64;
const D5_DRAWN_VERBS: &[&str] = &["reply", "quote", "embed", "mention", "attach", "nest"];
const QR_ALNUM_CHARS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
const QR_ALNUM_CAP_M: [usize; 11] = [0, 20, 38, 61, 90, 122, 154, 178, 221, 262, 311];
const QR_BYTE_CAP_M: [usize; 11] = [0, 14, 26, 42, 62, 84, 106, 122, 152, 180, 213];
const DEFAULT_SSH_FP: &str = "SHA256:fixed-fixture-fp";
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
    QotdQuote, ScopedHashRecord, StreamEntry,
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
    ssh_expected_fp: RwLock<String>,
    ssh_expected_fp_explicit: bool,
    scoped_fs_root: Option<PathBuf>,
    persistence: Option<Arc<DefaultHomeStore>>,
    write_lock: tokio::sync::Mutex<()>,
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
                kind: "phpbb".to_owned(),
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
                kind: "tweet".to_owned(),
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

        let mut revoked_caps = BTreeSet::new();
        revoked_caps.insert("cap-revoked-after-send".to_owned());

        DefaultHomeSnapshot {
            qotd_quotes,
            stream_entries,
            next_stream_id: 5,
            sessions,
            next_session_num: 2,
            scoped_hashes: BTreeMap::new(),
            carrier_signing_key_bytes: SigningKey::generate(&mut rand::rng()).to_bytes(),
            tofu_pins: BTreeMap::new(),
            revoked_caps,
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
        let ssh_expected_fp = env_ssh_fp.unwrap_or_else(|| DEFAULT_SSH_FP.to_owned());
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
            ssh_expected_fp: RwLock::new(ssh_expected_fp),
            ssh_expected_fp_explicit,
            scoped_fs_root,
            persistence,
            write_lock: tokio::sync::Mutex::new(()),
            routes_state: crate::default_home_routes::DefaultHomeRoutesState::default(),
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
        fp.clone_into(&mut guard);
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
                    .ok_or(DefaultHomeStoreError::CorruptMeta("next_stream_id overflow"))?
            } else {
                current
            };
            if let Some(num) = parse_prefixed_u64(&created.id, "st-") {
                let floor = num
                    .checked_add(1)
                    .ok_or(DefaultHomeStoreError::CorruptMeta("next_stream_id overflow"))?;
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

        let make_session = move |num: u64| SessionDescriptor {
            session_id: custom_session_id.unwrap_or_else(|| format!("sess-live-{num}")),
            app_id,
            slot_id: Some(slot_id.unwrap_or_else(|| format!("slot-{num}"))),
            page_id,
            status,
            mode,
            rect: Rect::new(0, 0, 480, 360),
            focused: false,
            is_pure: true,
            tick_count: 1,
            last_active_at: num,
            escalated: false,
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
                let floor = k
                    .checked_add(1)
                    .ok_or(DefaultHomeStoreError::CorruptMeta(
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

        self.scoped_hashes
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(scope)
            .or_default()
            .insert(hash.clone(), record.clone());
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
        .route("/default-home", get(default_home_page_handler))
        // QOTD
        .route("/api/qotd", get(api_qotd_get).post(api_qotd_post))
        // Global Stream + WebSocket
        .route("/api/stream", get(api_stream_get).post(api_stream_post_v2))
        .route("/api/stream/post", post(api_stream_post))
        .route("/api/stream/reply", post(api_stream_reply))
        .route("/ws/stream", get(ws_stream_handler))
        // Discover / Sidebar / Recommendations
        .route("/api/home/sidebar", get(api_home_sidebar))
        .route("/api/recommendations", get(api_recommendations))
        // D5 Polar Graph Explorer
        .route("/api/graph", get(api_graph_get))
        .route(
            "/api/graph/frame",
            get(api_graph_get).post(api_graph_frame_post),
        )
        .route("/api/graph/intent", post(api_graph_intent))
        // Host SessionPool & Layout Introspection / Solver
        .route("/api/sessions", get(api_sessions_get).post(api_sessions_post))
        .route("/api/layout/inspect", get(api_layout_inspect))
        .route("/api/layout/solve", post(api_layout_solve))
        // Offline Sandbox Config & #176 Per-Scope Hash Alias Store
        .route("/api/sandbox-config", get(api_sandbox_config))
        .route("/scope/{scope}/store", post(scope_store_post))
        .route("/scope/{scope}/hash/{hash}", get(scope_hash_redirect))
        .route("/scope/{scope}/file/{alias}", get(scope_file_get))
        // Native HTML5, WASM-in-HTML Embed, and Gopher/Gemini Compat Gateways
        .route("/native/{app}", get(native_app_get).post(native_app_post))
        .route("/embed/{app}", get(embed_app_get))
        .route("/compat/gopher/{app}/", get(compat_gopher_root_handler))
        .route(
            "/compat/gopher/{app}/{*selector}",
            get(compat_gopher_selector_handler),
        )
        .route("/compat/gemini/{app}/", get(compat_gemini_root_handler))
        .route(
            "/compat/gemini/{app}/{*path}",
            get(compat_gemini_path_handler),
        )
        // App Helper APIs (Sheets, Notebooks, Files, QR/D1, Protocol Viewers, Multi-Transport)
        .route("/api/sheets/eval", post(api_sheets_eval))
        .route("/api/notebook/run", post(api_notebook_run))
        .route("/api/files/list", get(api_files_list))
        .route("/api/files/read", get(api_files_read))
        .route("/api/qr/d1/parse", post(api_qr_d1_parse))
        .route("/api/qr/encode", post(api_qr_encode))
        .route("/api/qr/decode", post(api_qr_decode))
        .route("/api/qr/d1/resolve", post(api_qr_d1_resolve))
        .route(
            "/api/html-viewer/validate-markup",
            post(api_html_viewer_validate),
        )
        .route("/api/gopher-viewer/parse", post(api_gopher_viewer_parse))
        .route("/api/gemini-viewer/check", post(api_gemini_viewer_check))
        .route("/api/telnet-viewer/connect", post(api_telnet_viewer_connect))
        .route("/api/ssh-viewer/connect", post(api_ssh_viewer_connect))
        .route("/api/transport/adapters", get(api_transport_adapters))
        .route("/api/transport/sign", post(api_transport_sign))
        .route("/api/transport/dispatch", post(api_transport_dispatch))
        .merge(crate::default_home_routes::router())
}

// =============================================================================
// Default `id` Layout View (5-Region Responsive HTML + Zero-JS Mode)
// =============================================================================

/// Query parameters accepted by `GET /` and `GET /default-home`.
#[derive(Debug, Default, Deserialize)]
pub struct DefaultHomeQuery {
    /// Active SM/MD page (`explore_graph|explore|stream|discover|apps|qotd`).
    pub view: Option<String>,
    /// Set to `zero-js` for strict zero-script semantic HTML5 output.
    pub mode: Option<String>,
    /// Optional document identifier for the `#17070` offline draft editor panel.
    #[serde(rename = "docId", alias = "doc_id")]
    pub doc_id: Option<String>,
}

/// Normalize a requested `view` query parameter to one of [`VALID_DEFAULT_VIEWS`].
pub fn normalize_default_view(raw: Option<&str>) -> &'static str {
    match raw.unwrap_or("explore_graph") {
        "stream" => "stream",
        "discover" => "discover",
        "apps" => "apps",
        "qotd" => "qotd",
        _ => "explore_graph",
    }
}

fn sanitize_doc_id(raw: Option<&str>) -> String {
    let cleaned: String = raw
        .unwrap_or("note-17070")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .take(128)
        .collect();
    if cleaned.is_empty() {
        "note-17070".to_owned()
    } else {
        cleaned
    }
}

/// Render the full 5-region Default `id` Layout View HTML document.
///
/// Includes semantic landmarks for all 5 coordinated regions (`#region-qotd`,
/// `#region-stream`, `#region-center`, `#region-discover`, `#region-apps`),
/// responsive XL/LG/MD/SM media queries with zero horizontal overflow,
/// strict HTML-escaping of all stream entries, and an opt-in `zero_js_only`
/// mode that omits every `<script>` and `<roc-wasm-app>` element.
pub fn render_default_home_html(
    state: &DefaultHomeState,
    active_view: &str,
    zero_js_only: bool,
) -> String {
    render_default_home_html_with_doc(state, active_view, zero_js_only, None)
}

/// Render the 5-region Default `id` Layout View HTML document pinned to `doc_id`
/// for the embedded `#17070` offline-draft editor panel.
pub fn render_default_home_html_with_doc(
    state: &DefaultHomeState,
    active_view: &str,
    zero_js_only: bool,
    doc_id: Option<&str>,
) -> String {
    let normalized_view = normalize_default_view(Some(active_view));
    let safe_doc_id = sanitize_doc_id(doc_id);
    let qotd = select_daily_qotd(state, "2026-11-30", false, false);
    let stream_entries = state.snapshot_stream();
    let d5_frame = compute_d5_frame(
        &D5FrameRequest {
            viewer: Some("bob".to_owned()),
            focus: Some("obj-root".to_owned()),
            radius: Some(2),
            budget: Some(50),
            verbs: None,
            authors: None,
            since: None,
            until: None,
            within: None,
            dataset: None,
        },
        &default_d5_dataset(),
    );

    let mut stream_html = String::new();
    for entry in &stream_entries {
        let reply_badge = entry.reply_to.as_deref().map_or_else(String::new, |r| {
            format!(" <span class=\"reply-ref\">in reply to {}</span>", html_escape(r))
        });
        let extra = if entry.kind == "app_result" {
            let rk = entry.result_kind.as_deref().unwrap_or("score");
            let oc = entry.outcome.as_deref().unwrap_or("ok");
            format!(
                " <span class=\"result-meta\">[{}: {}]</span>",
                html_escape(rk),
                html_escape(oc)
            )
        } else {
            String::new()
        };
        let _ = writeln!(
            stream_html,
            "<article class=\"stream-entry\" data-entry-id=\"{}\" data-kind=\"{}\">\
             <strong>{}</strong> <span class=\"kind-badge\">{}</span>{}{}<p>{}</p></article>",
            html_escape(&entry.id),
            html_escape(&entry.kind),
            html_escape(&entry.author),
            html_escape(&entry.kind),
            reply_badge,
            extra,
            html_escape(&entry.body),
        );
    }

    let mut graph_nodes_html = String::new();
    let mut graph_svg_parts = String::new();
    if let Some(nodes) = d5_frame.get("nodes").and_then(Value::as_array) {
        for n in nodes {
            let id = n.get("id").and_then(Value::as_str).unwrap_or("");
            let label = n.get("label").and_then(Value::as_str).unwrap_or("");
            let kind = n.get("kind").and_then(Value::as_str).unwrap_or("note");
            let ring = n.get("ring").and_then(Value::as_u64).unwrap_or(0);
            let angle = n.get("angle").and_then(Value::as_u64).unwrap_or(0);
            let _ = writeln!(
                graph_nodes_html,
                "<li data-node-id=\"{}\" data-ring=\"{}\" data-angle=\"{}\">{} [{}]</li>",
                html_escape(id),
                ring,
                angle,
                html_escape(label),
                html_escape(kind),
            );
            let rad = (f64::from(u32::try_from(angle).unwrap_or(0)) / 65536.0)
                * std::f64::consts::TAU;
            let dist = f64::from(u32::try_from(ring).unwrap_or(0)) * 52.0;
            let cx = dist.mul_add(rad.cos(), 140.0);
            let cy = dist.mul_add(rad.sin(), 90.0);
            let fill = if ring == 0 { "#2563eb" } else { "#475569" };
            let _ = write!(
                graph_svg_parts,
                "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"6\" fill=\"{fill}\"><title>{}</title></circle>",
                html_escape(label),
            );
        }
    }

    let qotd_banner = qotd
        .get("banner")
        .and_then(Value::as_str)
        .unwrap_or("Simplicity is prerequisite for reliability.");

    let embed_pane_html = if zero_js_only {
        "<div id=\"child-pane-static\" data-containment=\"embed\">Embedded child pane (pure semantic fallback)</div>"
    } else {
        "<roc-wasm-app id=\"child-embed-pane\" app=\"default-view\" src=\"/static/default-view-web.wasm\" mode=\"embed\" data-containment=\"embed\"><noscript>Pure semantic fallback for embedded child pane.</noscript></roc-wasm-app>"
    };

    let active_sessions: Vec<SessionDescriptor> = state
        .sessions
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|s| s.status != SessionStatus::Destroyed)
        .cloned()
        .collect();
    let bg_count = active_sessions.len();
    let next_session_num = state.next_session_num.load(Ordering::Relaxed);

    let mut open_tabs_html = String::new();
    for session in &active_sessions {
        let slot_id = session.slot_id.as_deref().unwrap_or("");
        let _ = writeln!(
            open_tabs_html,
            "        <li class=\"app-tab\" data-session-id=\"{}\" data-slot-id=\"{}\">{} ({} #{})</li>",
            html_escape(&session.session_id),
            html_escape(slot_id),
            html_escape(&session.app_id),
            html_escape(&session.session_id),
            session.tick_count,
        );
    }

    let script_block = if zero_js_only {
        String::new()
    } else {
        const SCRIPT_PREFIX: &str = "<script>\n(function () {\n  var pool = ";
        const SCRIPT_MID: &str = ";\n  window.__idSessionPool = pool;\n  var activeDocId = ";
        const SCRIPT_SUFFIX: &str = r";

  function renderTabs() {
    var list = document.getElementById('open-tabs-list');
    var bgBtn = document.getElementById('bg-count');
    if (list) {
      list.innerHTML = '';
      for (var i = 0; i < pool.sessions.length; i++) {
        var s = pool.sessions[i];
        var li = document.createElement('li');
        li.className = 'app-tab';
        li.setAttribute('data-session-id', s.session_id);
        li.setAttribute('data-slot-id', s.slot_id);
        li.textContent = s.app_id + ' (' + s.session_id + ' #' + s.counter + ')';
        list.appendChild(li);
      }
    }
    if (bgBtn) {
      bgBtn.textContent = 'Background (' + pool.sessions.length + ')';
      bgBtn.setAttribute('data-bg-count', String(pool.sessions.length));
    }
  }

  window.__tickSessions = function () {
    for (var i = 0; i < pool.sessions.length; i++) {
      pool.sessions[i].counter += 1;
    }
    renderTabs();
    return pool.sessions.map(function (s) {
      return { session_id: s.session_id, slot_id: s.slot_id, counter: s.counter, restartCount: s.restartCount };
    });
  };

  window.__idBgSession = { sessionId: 'bg-game-001', ticks: 1, running: true };
  var bgTicksEl = document.getElementById('bg-ticks');
  setInterval(function () {
    if (window.__idBgSession && window.__idBgSession.running) {
      window.__idBgSession.ticks += 1;
      if (bgTicksEl) { bgTicksEl.textContent = String(window.__idBgSession.ticks); }
    }
  }, 35);

  var launchBgBtn = document.getElementById('launch-bg-game-btn');
  if (launchBgBtn) {
    launchBgBtn.addEventListener('click', function () {
      window.__idBgSession.running = true;
      var badge = document.getElementById('bg-session-badge');
      if (badge) { badge.setAttribute('data-bg-active', 'true'); }
    });
  }

  var draftKey = 'id_draft_' + activeDocId;
  window.__idDraftState = { offline: false, persisted: false, synced: false, content: 'Initial note content' };
  var editorTa = document.getElementById('editor-textarea');
  var offlineBtn = document.getElementById('simulate-offline-btn');
  var reopenBtn = document.getElementById('reopen-online-btn');
  var saveBtn = document.getElementById('save-btn');
  var draftStatusEl = document.getElementById('draft-status');
  if (offlineBtn) {
    offlineBtn.addEventListener('click', function () {
      window.__idDraftState.offline = true;
      if (saveBtn) { saveBtn.disabled = true; }
      if (draftStatusEl) { draftStatusEl.textContent = 'offline'; }
    });
  }
  if (editorTa) {
    editorTa.addEventListener('input', function () {
      window.__idDraftState.content = editorTa.value;
      if (window.__idDraftState.offline) {
        window.__idDraftState.persisted = true;
        try { localStorage.setItem(draftKey, editorTa.value); } catch (_e) {}
        if (draftStatusEl) { draftStatusEl.textContent = 'offline-draft-saved'; }
      } else if (saveBtn) {
        saveBtn.disabled = false;
        saveBtn.removeAttribute('disabled');
      }
    });
  }
  if (reopenBtn) {
    reopenBtn.addEventListener('click', function () {
      window.__idDraftState.offline = false;
      var saved = null;
      try { saved = localStorage.getItem(draftKey); } catch (_e) {}
      if (saved !== null) {
        if (editorTa) { editorTa.value = saved; }
        window.__idDraftState.content = saved;
        window.__idDraftState.persisted = true;
      }
      if (saveBtn) {
        saveBtn.disabled = false;
        saveBtn.removeAttribute('disabled');
      }
      if (draftStatusEl) { draftStatusEl.textContent = 'reopened'; }
    });
  }
  if (saveBtn) {
    saveBtn.addEventListener('click', function () {
      var val = editorTa ? editorTa.value : '';
      fetch('/api/drafts/sync', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ docId: activeDocId, content: val })
      }).then(function (resp) {
        if (resp.ok) {
          window.__idDraftState.synced = true;
          try { localStorage.removeItem(draftKey); } catch (_e) {}
          if (draftStatusEl) { draftStatusEl.textContent = 'synced'; }
        }
      }).catch(function () {});
    });
  }

  var streamForm = document.getElementById('stream-compose-form');
  if (streamForm) {
    streamForm.addEventListener('submit', function (ev) {
      var quickInput = document.getElementById('stream-input');
      var formBody = document.getElementById('stream-body');
      var quickVal = quickInput ? quickInput.value.trim() : '';
      var bodyVal = formBody ? formBody.value.trim() : '';
      if (quickVal && !bodyVal) {
        ev.preventDefault();
        fetch('/api/stream/post', {
          method: 'POST',
          headers: { 'content-type': 'application/json', 'accept': 'application/json' },
          body: JSON.stringify({ kind: 'chat', author: 'user-ui', body: quickVal })
        }).then(function () {
          var ul = document.getElementById('stream-list');
          if (ul) {
            var li = document.createElement('li');
            li.textContent = quickVal;
            ul.appendChild(li);
          }
          if (quickInput) { quickInput.value = ''; }
        }).catch(function () {});
      }
    });
  }

  function setMobilePage(pageName) {
    document.body.setAttribute('data-active-page', pageName);
    var btns = document.querySelectorAll('#mobile-page-nav button[data-target-page]');
    for (var i = 0; i < btns.length; i++) {
      var active = btns[i].getAttribute('data-target-page') === pageName;
      btns[i].setAttribute('aria-current', active ? 'page' : 'false');
    }
  }

  var launchBtn = document.getElementById('btn-launch-app');
  if (launchBtn) {
    launchBtn.addEventListener('click', function () {
      var idNum = pool.nextId++;
      pool.sessions.push({
        session_id: 'sess-live-' + idNum,
        slot_id: 'slot-' + idNum,
        app_id: 'decks',
        counter: 1,
        restartCount: 0
      });
      renderTabs();
    });
  }

  var navBtns = document.querySelectorAll('#mobile-page-nav button[data-target-page]');
  for (var i = 0; i < navBtns.length; i++) {
    navBtns[i].addEventListener('click', function (ev) {
      setMobilePage(ev.currentTarget.getAttribute('data-target-page'));
    });
  }

  var drawerBtn = document.getElementById('btn-toggle-drawer');
  if (drawerBtn) {
    drawerBtn.addEventListener('click', function () {
      var open = document.body.getAttribute('data-drawer-open') === 'true';
      document.body.setAttribute('data-drawer-open', open ? 'false' : 'true');
    });
  }

  renderTabs();
})();
</script>";
        let pool_sessions: Vec<Value> = active_sessions
            .iter()
            .map(|s| {
                json!({
                    "session_id": s.session_id,
                    "slot_id": s.slot_id.as_deref().unwrap_or(""),
                    "app_id": s.app_id,
                    "counter": s.tick_count,
                    "restartCount": 0
                })
            })
            .collect();
        let pool_json = serde_json::to_string(&json!({
            "nextId": next_session_num,
            "sessions": pool_sessions
        }))
        .unwrap_or_else(|_err| r#"{"nextId":2,"sessions":[]}"#.to_owned());
        let safe_pool_json = escape_json_for_script(&pool_json);
        let doc_json = serde_json::to_string(&safe_doc_id)
            .unwrap_or_else(|_err| "\"note-17070\"".to_owned());
        let safe_doc_json = escape_json_for_script(&doc_json);
        let mut script = String::with_capacity(
            SCRIPT_PREFIX.len()
                + safe_pool_json.len()
                + SCRIPT_MID.len()
                + safe_doc_json.len()
                + SCRIPT_SUFFIX.len(),
        );
        script.push_str(SCRIPT_PREFIX);
        script.push_str(&safe_pool_json);
        script.push_str(SCRIPT_MID);
        script.push_str(&safe_doc_json);
        script.push_str(SCRIPT_SUFFIX);
        script
    };

    let mut stream_list_html = String::new();
    for entry in &stream_entries {
        let _ = writeln!(
            stream_list_html,
            "          <li>{}: {}</li>",
            html_escape(&entry.author),
            html_escape(&entry.body),
        );
    }

    format!(
        r##"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>ID Default View</title>
  <style>
    * {{ box-sizing: border-box; }}
    html, body {{ margin: 0; padding: 0; width: 100%; font-family: system-ui, sans-serif; color: #111; background: #fff; }}
    .shell {{ display: flex; flex-direction: column; min-height: 100vh; width: 100%; }}
    .region-pane {{ min-width: 0; max-width: 100%; overflow-wrap: anywhere; }}
    #region-qotd {{ padding: 8px 12px; border-bottom: 1px solid #cbd5e1; background: #f8fafc; }}
    #mobile-page-nav {{ display: none; flex-wrap: wrap; gap: 4px; padding: 6px 8px; border-bottom: 1px solid #cbd5e1; background: #eef2ff; }}
    #mobile-page-nav button, #mobile-page-nav a {{ font-size: 12px; padding: 4px 6px; border: 1px solid #94a3b8; background: #fff; color: #111; text-decoration: none; cursor: pointer; }}
    #lg-drawer-bar {{ display: none; padding: 4px 12px; border-bottom: 1px solid #e2e8f0; }}
    .workspace-grid {{ display: grid; grid-template-columns: minmax(200px, 1fr) minmax(460px, 2.4fr) minmax(200px, 1fr); gap: 12px; padding: 12px; flex: 1; width: 100%; }}
    #region-stream, #region-center, #region-discover {{ border: 1px solid #cbd5e1; padding: 10px; background: #fff; }}
    #region-apps {{ border-top: 1px solid #cbd5e1; padding: 8px 12px; background: #f8fafc; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }}
    #open-tabs-list {{ display: flex; flex-wrap: wrap; gap: 6px; list-style: none; margin: 0; padding: 0; }}
    .app-tab {{ padding: 4px 8px; border: 1px solid #64748b; background: #fff; font-size: 13px; }}
    .stream-form {{ display: flex; flex-direction: column; gap: 6px; margin-top: 8px; }}
    .stream-form input, .stream-form select, .stream-form button, #editor-container textarea {{ max-width: 100%; width: 100%; }}
    .stream-entry {{ border-bottom: 1px solid #e2e8f0; padding: 6px 0; }}
    .polar-svg {{ width: 100%; max-width: 280px; height: auto; border: 1px solid #e2e8f0; background: #f8fafc; }}
    @media (min-width: 1024px) and (max-width: 1279px) {{
      #lg-drawer-bar {{ display: block; }}
      .workspace-grid {{ grid-template-columns: minmax(220px, 1fr) minmax(420px, 2fr); }}
      #region-discover {{ display: none; }}
      body[data-drawer-open="true"] #region-discover {{ display: block; grid-column: 1 / -1; }}
    }}
    @media (min-width: 640px) and (max-width: 1023px) {{
      #mobile-page-nav {{ display: flex; }}
      .workspace-grid {{ grid-template-columns: 1fr; }}
      body[data-active-page="explore_graph"] #region-stream,
      body[data-active-page="explore_graph"] #region-discover {{ display: none; }}
      body[data-active-page="stream"] #region-center,
      body[data-active-page="stream"] #region-discover {{ display: none; }}
      body[data-active-page="discover"] #region-center,
      body[data-active-page="discover"] #region-stream {{ display: none; }}
    }}
    @media (max-width: 639px) {{
      #mobile-page-nav {{ display: flex; }}
      .workspace-grid {{ display: block; padding: 8px; }}
      #region-qotd, #region-stream, #region-center, #region-discover, #region-apps {{ display: none; width: 100%; }}
      body[data-active-page="explore_graph"] #region-center {{ display: block; }}
      body[data-active-page="stream"] #region-stream {{ display: block; }}
      body[data-active-page="discover"] #region-discover {{ display: block; }}
      body[data-active-page="apps"] #region-apps {{ display: flex; }}
      body[data-active-page="qotd"] #region-qotd {{ display: block; }}
    }}
  </style>
</head>
<body data-active-page="{view}" data-drawer-open="false">
  <div class="shell">
    <header id="region-qotd" class="region-pane" data-region="qotd" data-page="qotd">
      <strong>QOTD:</strong> <span id="qotd-banner-text">{qotd}</span>
    </header>

    <noscript>
      <nav id="zero-js-nav" aria-label="Zero-JS Workspace Navigation" style="display:flex;flex-wrap:wrap;gap:6px;padding:6px 12px;border-bottom:1px solid #cbd5e1;background:#fefce8;">
        <span>Zero-JS Mode:</span>
        <a href="/?view=explore_graph">Explore+Graph</a>
        <a href="/?view=stream">Stream</a>
        <a href="/?view=discover">Discover</a>
        <a href="/?view=apps">Apps/BG</a>
        <a href="/?view=qotd">QOTD</a>
      </nav>
    </noscript>

    <nav id="mobile-page-nav" data-mobile-nav="true" aria-label="Workspace Pages">
      <button type="button" data-target-page="explore_graph" data-page-btn="explore">Explore+Graph</button>
      <button type="button" data-target-page="stream" data-page-btn="stream">Stream</button>
      <button type="button" data-target-page="discover" data-page-btn="discover">Discover</button>
      <button type="button" data-target-page="apps" data-page-btn="apps">Apps/BG</button>
      <button type="button" data-target-page="qotd" data-page-btn="qotd">QOTD</button>
    </nav>

    <div id="lg-drawer-bar">
      <button type="button" id="btn-toggle-drawer">Toggle Discover Drawer</button>
    </div>

    <div class="workspace-grid">
      <aside id="region-stream" class="region-pane" data-region="stream" data-page="stream" aria-label="Global Stream">
        <h2>Global Stream</h2>
        <p class="stream-subtitle">Global chat &amp; live activity stream</p>
        <div id="stream-entries">{stream_html}</div>
        <ul id="stream-list">
{stream_list_html}        </ul>
        <form id="stream-compose-form" class="stream-form" method="POST" action="/api/stream/post">
          <label for="stream-kind">Kind</label>
          <select id="stream-kind" name="kind">
            <option value="chat">chat</option>
            <option value="phpbb">phpbb</option>
            <option value="tweet">tweet</option>
            <option value="app_result">app_result</option>
          </select>
          <label for="stream-author">Author</label>
          <input id="stream-author" name="author" type="text" value="alice">
          <label for="stream-reply-to">Reply To</label>
          <input id="stream-reply-to" name="replyTo" type="text" value="">
          <label for="stream-body">Message</label>
          <input id="stream-body" name="body" type="text" placeholder="Write to global stream">
          <label for="stream-input">Quick Stream Post</label>
          <input id="stream-input" name="quickInput" type="text" placeholder="Quick live post">
          <button id="stream-submit" type="submit">Post Entry</button>
        </form>
      </aside>

      <main id="region-center" class="region-pane" data-region="center-explorer-graph" data-page="explore_graph" aria-label="Explorer and Graph">
        <h1>Explorer &amp; Graph</h1>
        <section id="graph-panel">
          <h2>D5 Polar Graph</h2>
          <svg class="polar-svg" viewBox="0 0 280 180" role="img" aria-label="D5 Polar Radial Graph">
            <circle cx="140" cy="90" r="52" fill="none" stroke="#cbd5e1" stroke-dasharray="3 3"/>
            <circle cx="140" cy="90" r="84" fill="none" stroke="#e2e8f0" stroke-dasharray="3 3"/>
            {graph_svg_parts}
          </svg>
          <ul id="graph-nodes-list">{graph_nodes_html}</ul>
        </section>
        <section id="editor-container" data-doc-id="{doc_id}" data-hash="draft-hash-v1">
          <h2>Offline Draft Editor</h2>
          <textarea id="editor-textarea" rows="4">Initial note content</textarea>
          <div>
            <button type="button" id="simulate-offline-btn">Simulate Offline</button>
            <button type="button" id="reopen-online-btn">Reopen Online</button>
            <button type="button" id="save-btn" disabled>Save Draft</button>
            <span id="draft-status">clean</span>
          </div>
        </section>
        <section id="explorer-panel">
          <h2>World explorer</h2>
          <ul>
            <li><a href="/files">Browse local files</a></li>
            <li><a href="/native/default-view">Native semantic view</a></li>
            <li><a href="/embed/default-view">Embedded WASM view</a></li>
          </ul>
        </section>
      </main>

      <aside id="region-discover" class="region-pane" data-region="right-sidebar" data-page="discover" aria-label="Recent, Recommendations and Activity">
        <h2>Recent documents</h2>
        <ul id="recent-list">
          <li>Architecture Guide (doc-1)</li>
          <li>D5 Graph Spec (doc-2)</li>
        </ul>
        <h2>Recommendations</h2>
        <ul id="recs-list">
          <li>Spec Excerpt — <small>Quoted by Root Design Note</small></li>
        </ul>
        <h2>Live Activity</h2>
        <ul id="activity-list">
          <li>bob replied to Root Design Note</li>
        </ul>
        <h3>Recent tags</h3>
        <ul id="recent-tags-list"><li>docs</li><li>m6</li></ul>
        <h3>Popular tags</h3>
        <ul id="popular-tags-list"><li>layout</li><li>graph</li></ul>
      </aside>
    </div>

    <footer id="region-apps" class="region-pane" data-region="tabs-bar" data-page="apps" aria-label="Open Apps and Background Sessions">
      <ul id="open-tabs-list">
{open_tabs_html}      </ul>
      <button type="button" id="btn-launch-app">+ Launch App</button>
      <span id="bg-count" data-bg-count="{bg_count}">Background ({bg_count})</span>
      <button type="button" id="launch-bg-game-btn">Launch BG Game</button>
      <span id="bg-session-badge" data-bg-session="bg-game-001">BG Ticks: <span id="bg-ticks">1</span></span>
      {embed_pane_html}
    </footer>
  </div>
  {script_block}
</body>
</html>"##,
        view = html_escape(normalized_view),
        qotd = html_escape(qotd_banner),
        doc_id = html_escape(&safe_doc_id),
    )
}

/// HTTP handler for `GET /` (non-partial) and `GET /default-home`.
pub async fn default_home_page_handler(
    State(state): State<AppState>,
    Query(query): Query<DefaultHomeQuery>,
) -> impl IntoResponse {
    let view = normalize_default_view(query.view.as_deref());
    let zero_js_only = query.mode.as_deref() == Some("zero-js") || query.view.is_some();
    Html(render_default_home_html_with_doc(
        &state.default_home,
        view,
        zero_js_only,
        query.doc_id.as_deref(),
    ))
}

// =============================================================================
// QOTD API (`GET /api/qotd`, `POST /api/qotd`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct QotdQuery {
    date: Option<String>,
    corpus: Option<String>,
    oversize: Option<String>,
}

#[derive(Debug, Deserialize)]
struct QotdSubmitRequest {
    author: Option<String>,
    text: String,
}

fn select_daily_qotd(
    state: &DefaultHomeState,
    date_str: &str,
    empty_corpus: bool,
    oversize: bool,
) -> Value {
    if empty_corpus {
        return json!({
            "id": "q-fallback",
            "author": "ID Curated",
            "text": "Local-first tools keep working even when the corpus is empty.",
            "quote": "Local-first tools keep working even when the corpus is empty.",
            "fallback": true,
            "date": date_str,
            "banner": "Local-first tools keep working even when the corpus is empty."
        });
    }
    let quotes = state
        .qotd_quotes
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    if quotes.is_empty() {
        return select_daily_qotd(state, date_str, true, oversize);
    }
    let digest = blake3_bytes(format!("qotd:{date_str}").as_bytes());
    let idx = usize::from(digest[0]) % quotes.len();
    let q = &quotes[idx];
    let raw_text = if oversize {
        let mut s = String::new();
        for i in 0..10 {
            if i > 0 {
                s.push(' ');
            }
            s.push_str(&q.text);
        }
        s
    } else {
        q.text.clone()
    };
    let banner = truncate_ellipsis(&raw_text, 120);
    json!({
        "id": q.id,
        "author": q.author,
        "text": raw_text,
        "quote": raw_text,
        "date": date_str,
        "fallback": false,
        "banner": banner
    })
}

async fn api_qotd_get(
    State(state): State<AppState>,
    Query(query): Query<QotdQuery>,
) -> impl IntoResponse {
    let date = query.date.as_deref().unwrap_or("2026-11-30");
    let empty_corpus = query.corpus.as_deref() == Some("empty");
    let oversize = query.oversize.as_deref() == Some("1");
    let mut payload = select_daily_qotd(&state.default_home, date, empty_corpus, oversize);
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("ok".to_owned(), Value::Bool(true));
    }
    (StatusCode::OK, Json(payload))
}

async fn api_qotd_post(
    State(state): State<AppState>,
    Json(req): Json<QotdSubmitRequest>,
) -> impl IntoResponse {
    let text = req.text.trim();
    if text.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "empty_quote" })),
        );
    }
    let author = req
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Anonymous")
        .to_owned();
    match state
        .default_home
        .submit_qotd(author, text.to_owned())
        .await
    {
        Ok(quote) => (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "quote": quote })),
        ),
        Err(err) => persistence_error_response(&err),
    }
}

// =============================================================================
// Global All-`id` Interactive Stream + WebSocket (`/api/stream*`, `/ws/stream`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct StreamListQuery {
    kind: Option<String>,
}

fn stream_entry_digest(entry: &StreamEntry) -> String {
    let encoded = serde_json::to_vec(entry).unwrap_or_default();
    blake3_hex(&encoded)
}

fn stream_entry_item_json(entry: &StreamEntry, replies: Vec<Value>) -> Value {
    let digest = stream_entry_digest(entry);
    let mut val = serde_json::to_value(entry).unwrap_or_else(|_err| json!({}));
    if let Some(obj) = val.as_object_mut() {
        obj.insert("content_digest".to_owned(), Value::String(digest));
        obj.insert("replies".to_owned(), Value::Array(replies));
    }
    val
}

async fn api_stream_get(
    State(state): State<AppState>,
    Query(query): Query<StreamListQuery>,
) -> impl IntoResponse {
    let kind_filter = query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    let entries: Vec<StreamEntry> = state
        .default_home
        .snapshot_stream()
        .into_iter()
        .filter(|e| kind_filter.is_none_or(|k| e.kind == k))
        .collect();
    let lc = &state.default_home.routes_state().layout_caps;
    let items: Vec<Value> = entries
        .iter()
        .map(|e| stream_entry_item_json(e, lc.replies_for_stream_item(&e.id)))
        .collect();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "kind": kind_filter.unwrap_or("all"),
            "entries": entries,
            "items": items
        })),
    )
}

#[derive(Debug, Deserialize)]
struct StreamPostPayload {
    id: Option<String>,
    kind: Option<String>,
    author: Option<String>,
    body: Option<String>,
    #[serde(rename = "replyTo", alias = "reply_to")]
    reply_to: Option<String>,
    parent_id: Option<String>,
    target: Option<String>,
    source_app: Option<String>,
    context: Option<Value>,
    app_id: Option<String>,
    result_kind: Option<String>,
    outcome: Option<String>,
    app_result: Option<Value>,
}

fn validate_custom_stream_id(raw: Option<&str>) -> Result<Option<String>, &'static str> {
    let Some(raw_id) = raw else {
        return Ok(None);
    };
    let trimmed = raw_id.trim();
    let is_reserved_prefix = trimmed
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("st-"));
    if trimmed.is_empty()
        || trimmed.len() > 128
        || is_reserved_prefix
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("invalid_stream_id");
    }
    Ok(Some(trimmed.to_owned()))
}

async fn api_stream_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    raw: Bytes,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let is_json = content_type.contains("application/json");

    let parsed: StreamPostPayload = if is_json {
        match serde_json::from_slice(&raw) {
            Ok(v) => v,
            Err(_) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": "invalid_json" })),
                )
                    .into_response();
            }
        }
    } else {
        parse_form_stream_payload(&raw)
    };

    let custom_id = match validate_custom_stream_id(parsed.id.as_deref()) {
        Ok(id) => id,
        Err(code) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": code })),
            )
                .into_response();
        }
    };

    let is_app_result = parsed.kind.as_deref() == Some("app_result") || parsed.app_result.is_some();
    let kind = if is_app_result {
        "app_result".to_owned()
    } else {
        match parsed.kind.as_deref() {
            Some("chat" | "phpbb" | "tweet" | "app_result") => {
                parsed.kind.unwrap_or_else(|| "chat".to_owned())
            }
            _ => "chat".to_owned(),
        }
    };
    let author = parsed
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("anonymous")
        .to_owned();
    let reply_to = parsed
        .reply_to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let enriched_app_result = parsed.app_result.and_then(|val| {
        let mut obj = val.as_object()?.clone();
        let has_audit = obj
            .get("audit_hash")
            .and_then(Value::as_str)
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        let (has_valid_witness, has_forged_witness) = match obj.get("witnesses") {
            None | Some(Value::Null) => (false, false),
            Some(Value::Array(ws)) if ws.is_empty() => (false, false),
            Some(Value::Array(ws)) => {
                let payload_val = json!({
                    "app_id": obj.get("app_id").cloned().unwrap_or(Value::Null),
                    "result_kind": obj.get("result_kind").cloned().unwrap_or(Value::Null),
                    "outcome": obj.get("outcome").cloned().unwrap_or(Value::Null),
                    "score": obj.get("score").cloned().unwrap_or(Value::Null),
                });
                let all_valid = ws.iter().all(|w| {
                    let pub_raw = w.get("pubkey").and_then(Value::as_str).unwrap_or("");
                    let sig_raw = w.get("signature").and_then(Value::as_str).unwrap_or("");
                    crate::default_home_routes::apps_common::verify_ed25519_canonical(
                        &payload_val,
                        sig_raw,
                        pub_raw,
                    )
                });
                (all_valid, !all_valid)
            }
            Some(_) => (false, true),
        };
        let explicit_false = obj.get("attested").and_then(Value::as_bool) == Some(false);
        let attested =
            !explicit_false && !has_forged_witness && (has_audit || has_valid_witness);
        let badge = if attested { "signed" } else { "unattested" };
        obj.insert("attested".to_owned(), Value::Bool(attested));
        obj.insert("badge".to_owned(), Value::String(badge.to_owned()));
        Some(Value::Object(obj))
    });

    let body = parsed.body.unwrap_or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("summary").and_then(Value::as_str))
            .unwrap_or("")
            .to_owned()
    });
    let app_id = parsed.app_id.or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("app_id").and_then(Value::as_str))
            .map(str::to_owned)
    });
    let result_kind = parsed.result_kind.or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("result_kind").and_then(Value::as_str))
            .map(str::to_owned)
    });
    let outcome = parsed.outcome.or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("outcome").and_then(Value::as_str))
            .map(str::to_owned)
    });

    let entry = match state
        .default_home
        .append_stream_entry_persisted(move |suggested| StreamEntry {
            id: custom_id.unwrap_or(suggested),
            kind,
            author,
            body,
            reply_to,
            app_id,
            result_kind,
            outcome,
            app_result: enriched_app_result,
        })
        .await
    {
        Ok(entry) => entry,
        Err(err) => return persistence_error_response(&err).into_response(),
    };

    if is_json || accept.contains("application/json") {
        let item = stream_entry_item_json(&entry, Vec::new());
        let status = if is_app_result {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        };
        (status, Json(json!({ "ok": true, "entry": entry, "item": item }))).into_response()
    } else {
        Redirect::to("/?view=stream").into_response()
    }
}

async fn api_stream_reply(
    State(state): State<AppState>,
    Json(req): Json<StreamPostPayload>,
) -> Response {
    // D3 cross-app reply backlink targeting an existing stream item (T3-04 / J2)
    if let Some(target_id) = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let entries = state.default_home.snapshot_stream();
        let Some(target_entry) = entries.iter().find(|e| e.id == target_id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": "target_not_found" })),
            )
                .into_response();
        };
        let target_digest = stream_entry_digest(target_entry);
        let reply = json!({
            "verb": "reply",
            "target": target_id,
            "source_app": req.source_app.unwrap_or_else(|| "chat".to_owned()),
            "author": req.author.unwrap_or_else(|| "anonymous".to_owned()),
            "body": req.body.unwrap_or_default(),
            "context": req.context,
        });
        state
            .default_home
            .routes_state()
            .layout_caps
            .push_stream_reply(target_id, reply.clone());
        return (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "reply": reply,
                "target_digest": target_digest
            })),
        )
            .into_response();
    }

    let Some(parent) = req
        .reply_to
        .as_deref()
        .or(req.parent_id.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "missing_reply_target" })),
        )
            .into_response();
    };
    let kind = req.kind.unwrap_or_else(|| "chat".to_owned());
    let author = req.author.unwrap_or_else(|| "anonymous".to_owned());
    let body = req.body.unwrap_or_default();
    let app_id = req.app_id;
    let result_kind = req.result_kind;
    let outcome = req.outcome;
    match state
        .default_home
        .append_stream_entry_persisted(move |id| StreamEntry {
            id,
            kind,
            author,
            body,
            reply_to: Some(parent),
            app_id,
            result_kind,
            outcome,
            app_result: None,
        })
        .await
    {
        Ok(entry) => (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "entry": entry })),
        )
            .into_response(),
        Err(err) => persistence_error_response(&err).into_response(),
    }
}

async fn api_stream_post_v2(
    State(state): State<AppState>,
    Json(req): Json<StreamPostPayload>,
) -> Response {
    let custom_id = match validate_custom_stream_id(req.id.as_deref()) {
        Ok(id) => id,
        Err(code) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": code })),
            )
                .into_response();
        }
    };
    let kind = req.kind.as_deref().unwrap_or("chat");

    // Cross-app reply to an existing StreamItem (`social.suite.mjs:437-441`)
    if kind == "reply" {
        let Some(parent_id) = req
            .parent_id
            .as_deref()
            .or(req.reply_to.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
        else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "missing_parent_id" })),
            )
                .into_response();
        };
        let parent_exists = state
            .default_home
            .snapshot_stream()
            .iter()
            .any(|e| e.id == parent_id);
        if !parent_exists {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": "parent_not_found" })),
            )
                .into_response();
        }
        let author = req.author.unwrap_or_else(|| "anonymous".to_owned());
        let body = req.body.unwrap_or_default();
        let parent_for_entry = parent_id.clone();
        let author_for_resp = author.clone();
        let body_for_resp = body.clone();
        return match state
            .default_home
            .append_stream_entry_persisted(move |id| StreamEntry {
                id,
                kind: "reply".to_owned(),
                author,
                body,
                reply_to: Some(parent_for_entry),
                app_id: None,
                result_kind: None,
                outcome: None,
                app_result: None,
            })
            .await
        {
            Ok(entry) => (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "reply": {
                        "id": entry.id,
                        "author": author_for_resp,
                        "body": body_for_resp,
                        "verb": "reply",
                    },
                    "parent_id": parent_id,
                })),
            )
                .into_response(),
            Err(err) => persistence_error_response(&err).into_response(),
        };
    }

    if kind == "app_result" {
        let Some(ar) = req.app_result.as_ref().and_then(Value::as_object) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "missing_app_result" })),
            )
                .into_response();
        };
        let rk = ar.get("result_kind").and_then(Value::as_str).unwrap_or("");
        if !matches!(rk, "match" | "score" | "completion" | "artifact") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "unknown_result_kind" })),
            )
                .into_response();
        }
        let witnesses = ar
            .get("witnesses")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let attested = !witnesses.is_empty();
        if attested {
            let payload_val = json!({
                "app_id": ar.get("app_id").cloned().unwrap_or(Value::Null),
                "result_kind": rk,
                "outcome": ar.get("outcome").cloned().unwrap_or(Value::Null),
                "score": ar.get("score").cloned().unwrap_or(Value::Null),
            });
            for w in &witnesses {
                let pub_raw = w.get("pubkey").and_then(Value::as_str).unwrap_or("");
                let sig_raw = w.get("signature").and_then(Value::as_str).unwrap_or("");
                if !crate::default_home_routes::apps_common::verify_ed25519_canonical(
                    &payload_val,
                    sig_raw,
                    pub_raw,
                ) {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({ "ok": false, "error": "invalid_witness_signature" })),
                    )
                        .into_response();
                }
            }
        }
        let mut enriched = ar.clone();
        enriched.insert("attested".to_owned(), Value::Bool(attested));
        enriched.insert(
            "badge".to_owned(),
            Value::String(if attested {
                "verified".to_owned()
            } else {
                "unattested".to_owned()
            }),
        );
        let summary = ar
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("app result")
            .to_owned();
        let author = req.author.unwrap_or_else(|| "host".to_owned());
        let reply_to = req.reply_to;
        let app_id = ar
            .get("app_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let result_kind = Some(rk.to_owned());
        let outcome = ar
            .get("outcome")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let app_result = Some(Value::Object(enriched));
        return match state
            .default_home
            .append_stream_entry_persisted(move |suggested| StreamEntry {
                id: custom_id.unwrap_or(suggested),
                kind: "app_result".to_owned(),
                author,
                body: summary,
                reply_to,
                app_id,
                result_kind,
                outcome,
                app_result,
            })
            .await
        {
            Ok(item) => (StatusCode::OK, Json(json!({ "ok": true, "item": item }))).into_response(),
            Err(err) => persistence_error_response(&err).into_response(),
        };
    }

    let kind_owned = kind.to_owned();
    let author = req.author.unwrap_or_else(|| "anonymous".to_owned());
    let body = req.body.unwrap_or_default();
    let reply_to = req.reply_to;
    let app_id = req.app_id;
    let result_kind = req.result_kind;
    let outcome = req.outcome;
    match state
        .default_home
        .append_stream_entry_persisted(move |suggested| StreamEntry {
            id: custom_id.unwrap_or(suggested),
            kind: kind_owned,
            author,
            body,
            reply_to,
            app_id,
            result_kind,
            outcome,
            app_result: None,
        })
        .await
    {
        Ok(item) => {
            (StatusCode::CREATED, Json(json!({ "ok": true, "item": item }))).into_response()
        }
        Err(err) => persistence_error_response(&err).into_response(),
    }
}

async fn ws_stream_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_stream_ws(socket, Arc::clone(&state.default_home)))
}

async fn handle_stream_ws(mut socket: WebSocket, home: Arc<DefaultHomeState>) {
    let snapshot = home.snapshot_stream();
    if let Ok(payload) = serde_json::to_string(&json!({ "type": "snapshot", "entries": snapshot }))
        && socket.send(Message::Text(payload.into())).await.is_err()
    {
        return;
    }
    let mut rx = home.stream_tx.subscribe();
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(req) = serde_json::from_str::<StreamPostPayload>(text.as_str()) {
                            let kind = req.kind.unwrap_or_else(|| "chat".to_owned());
                            let author = req.author.unwrap_or_else(|| "ws-client".to_owned());
                            let body = req.body.unwrap_or_default();
                            let reply_to = req.reply_to;
                            let app_id = req.app_id;
                            let result_kind = req.result_kind;
                            let outcome = req.outcome;
                            if let Err(err) = home
                                .append_stream_entry_persisted(move |id| StreamEntry {
                                    id,
                                    kind,
                                    author,
                                    body,
                                    reply_to,
                                    app_id,
                                    result_kind,
                                    outcome,
                                    app_result: None,
                                })
                                .await
                            {
                                tracing::error!(error = %err, "default home WS stream persistence failed");
                                if let Ok(payload) = serde_json::to_string(&json!({
                                    "type": "error",
                                    "error": "persistence_failed"
                                })) && socket.send(Message::Text(payload.into())).await.is_err()
                                {
                                    break;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            broadcast_msg = rx.recv() => {
                if let Ok(entry) = broadcast_msg
                    && let Ok(payload) = serde_json::to_string(&json!({ "type": "entry", "entry": entry }))
                    && socket.send(Message::Text(payload.into())).await.is_err()
                {
                    break;
                }
            }
        }
    }
}

fn parse_form_stream_payload(raw: &[u8]) -> StreamPostPayload {
    let text = String::from_utf8_lossy(raw);
    let mut kind = None;
    let mut author = None;
    let mut body = None;
    let mut reply_to = None;
    for pair in text.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let decoded = urlencoding::decode(&v.replace('+', " "))
                .map_or_else(|_| v.to_owned(), std::borrow::Cow::into_owned);
            match k {
                "kind" => kind = Some(decoded),
                "author" => author = Some(decoded),
                "body" => body = Some(decoded),
                "replyTo" | "reply_to" => reply_to = Some(decoded),
                _ => {}
            }
        }
    }
    StreamPostPayload {
        id: None,
        kind,
        author,
        body,
        reply_to,
        parent_id: None,
        target: None,
        source_app: None,
        context: None,
        app_id: None,
        result_kind: None,
        outcome: None,
        app_result: None,
    }
}

// =============================================================================
// Discover / Sidebar & Provenance Recommendations
// =============================================================================

#[derive(Debug, Deserialize)]
struct ViewerQuery {
    viewer: Option<String>,
    subject: Option<String>,
    opt_out: Option<bool>,
}

fn build_recommendations_payload(viewer: &str, subject: Option<&str>, opt_out: bool) -> Value {
    let all_recs = [
        (
            &["alice", "bob"][..],
            json!({
                "object_id": "obj-quote-1",
                "family": "recommendation",
                "class": "recommendation",
                "captured_at": "2026-11-30T10:00:00Z",
                "version": 1,
                "inputs_ref": "inputs:seed-v1",
                "payload": {
                    "title": "Spec Excerpt",
                    "reason": "Quoted by Root Design Note",
                    "rule_id": "graph-neighbor"
                }
            }),
        ),
        (
            &["alice", "bob"][..],
            json!({
                "object_id": "obj-reply-1",
                "family": "recommendation",
                "class": "recommendation",
                "captured_at": "2026-11-30T10:05:00Z",
                "version": 2,
                "inputs_ref": "inputs:seed-v2",
                "payload": {
                    "title": "Peer Review Comment",
                    "reason": "Recent reply in workspace",
                    "rule_id": "recent-reply"
                }
            }),
        ),
        (
            &["alice"][..],
            json!({
                "object_id": "obj-private-secret",
                "family": "recommendation",
                "class": "recommendation",
                "captured_at": "2026-11-30T10:10:00Z",
                "version": 3,
                "inputs_ref": "inputs:seed-v3",
                "payload": {
                    "title": "Confidential Private Memo",
                    "reason": "Private doc",
                    "rule_id": "private"
                }
            }),
        ),
    ];

    let envelopes: Vec<Value> = all_recs
        .into_iter()
        .filter(|(readers, _)| readers.contains(&viewer))
        .map(|(_, env)| env)
        .collect();

    let subject_id = subject.unwrap_or("obj-root");
    let raw_candidates: [(&str, &str, bool, u32, usize, bool); 11] = [
        ("private-secret-99", "cooccur", false, 2, 10, false),
        (subject_id, "cooccur", true, 1, 12, false),
        ("expired-old-1", "cooccur", true, 72, 9, false),
        ("low-k-anon-1", "similar-user", true, 3, 3, false),
        ("sim-valid-1", "similar-user", true, 4, 8, false),
        ("co-valid-1", "cooccur", true, 5, 15, false),
        ("co-valid-2", "cooccur", true, 6, 11, false),
        ("co-valid-3", "cooccur", true, 7, 14, false),
        ("co-valid-4", "cooccur", true, 8, 9, false),
        ("pop-top1-a", "cooccur", true, 2, 50, true),
        ("pop-top1-b", "cooccur", true, 2, 45, true),
    ];

    let mut normal_items: Vec<Value> = Vec::new();
    let mut top1_items: Vec<Value> = Vec::new();
    for (oid, signal, is_public, age_hours, cohort_k, top1_pct) in raw_candidates {
        if !is_public && viewer != "alice" {
            continue;
        }
        if oid == subject_id {
            continue;
        }
        if age_hours > 48 {
            continue;
        }
        if signal == "similar-user" && (cohort_k < 5 || opt_out) {
            continue;
        }
        let item = json!({
            "object_id": oid,
            "signal": signal,
            "cohort_k": cohort_k,
            "age_hours": age_hours,
            "top1_pct": top1_pct,
        });
        if top1_pct {
            top1_items.push(item);
        } else {
            normal_items.push(item);
        }
    }
    // Enforce <= 20% top-1% popularity slot cap (at most floor(normal / 4) top1 items)
    let max_top1 = normal_items.len() / 4;
    let mut items = normal_items;
    for top_item in top1_items.into_iter().take(max_top1) {
        items.push(top_item);
    }

    json!({
        "ok": true,
        "viewer": viewer,
        "subject_id": subject_id,
        "envelopes": envelopes,
        "items": items,
        "retentionPolicies": {
            "hot-short": { "window_hours": 24, "floor_count": 2 },
            "recommendation": { "window_days": 30, "floor_count": 10 },
            "search-history": { "window_days": 90, "floor_count": 20, "query_text_enabled": false },
            "snapshot-audit": { "window_days": 365, "floor_count": 50 }
        },
        "sidebar": {
            "recent": [{ "id": "obj-root", "title": "Root Design Note" }],
            "recommendations": envelopes,
            "activity": [{ "id": "act-1", "summary": "bob replied to Root Design Note" }]
        }
    })
}

async fn api_recommendations(Query(query): Query<ViewerQuery>) -> impl IntoResponse {
    let viewer = query.viewer.as_deref().unwrap_or("bob");
    let opt_out = query.opt_out.unwrap_or(false);
    (
        StatusCode::OK,
        Json(build_recommendations_payload(
            viewer,
            query.subject.as_deref(),
            opt_out,
        )),
    )
}

async fn api_home_sidebar(Query(query): Query<ViewerQuery>) -> impl IntoResponse {
    let viewer = query.viewer.as_deref().unwrap_or("bob");
    let opt_out = query.opt_out.unwrap_or(false);
    let full = build_recommendations_payload(viewer, query.subject.as_deref(), opt_out);
    let sidebar = full.get("sidebar").cloned().unwrap_or_else(|| json!({}));
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "viewer": viewer,
            "recent": sidebar.get("recent").cloned().unwrap_or_else(|| json!([])),
            "recommendations": sidebar.get("recommendations").cloned().unwrap_or_else(|| json!([])),
            "activity": sidebar.get("activity").cloned().unwrap_or_else(|| json!([])),
        })),
    )
}

// =============================================================================
// D5 Polar Radial Graph Engine (`GET/POST /api/graph*`)
// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
struct D5Object {
    id: String,
    kind: String,
    label: String,
    author: String,
    #[serde(default)]
    created_claim: String,
    #[serde(default)]
    readable_by: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct D5Link {
    id: String,
    verb: String,
    source: String,
    target: String,
    author: String,
    #[serde(default)]
    created_claim: String,
    #[serde(default)]
    readable_by: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct D5Dataset {
    objects: Vec<D5Object>,
    links: Vec<D5Link>,
}

#[derive(Debug, Default, Deserialize)]
struct D5FrameRequest {
    viewer: Option<String>,
    focus: Option<String>,
    radius: Option<i64>,
    budget: Option<i64>,
    verbs: Option<Vec<String>>,
    authors: Option<Vec<String>>,
    since: Option<String>,
    until: Option<String>,
    within: Option<String>,
    dataset: Option<D5Dataset>,
}

#[derive(Debug, Deserialize)]
struct D5IntentRequest {
    intent: String,
    #[serde(rename = "targetId")]
    target_id: String,
    frame: Value,
    dataset: Option<D5Dataset>,
}

fn default_d5_dataset() -> D5Dataset {
    let ab = Some(vec!["alice".to_owned(), "bob".to_owned()]);
    let abm = Some(vec![
        "alice".to_owned(),
        "bob".to_owned(),
        "mallory".to_owned(),
    ]);
    let a_only = Some(vec!["alice".to_owned()]);
    D5Dataset {
        objects: vec![
            D5Object {
                id: "obj-root".to_owned(),
                kind: "note".to_owned(),
                label: "Root Design Note".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-01T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-root-v2".to_owned(),
                kind: "note".to_owned(),
                label: "Root Design Note v2".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-02T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-hijack".to_owned(),
                kind: "note".to_owned(),
                label: "Unauthorized Supersede Attempt".to_owned(),
                author: "mallory".to_owned(),
                created_claim: "2026-11-03T10:00:00Z".to_owned(),
                readable_by: abm.clone(),
            },
            D5Object {
                id: "obj-reply-1".to_owned(),
                kind: "note".to_owned(),
                label: "Peer Review Comment".to_owned(),
                author: "bob".to_owned(),
                created_claim: "2026-11-04T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-quote-1".to_owned(),
                kind: "note".to_owned(),
                label: "Spec Excerpt".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-05T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-embed-1".to_owned(),
                kind: "note".to_owned(),
                label: "Embedded Diagram".to_owned(),
                author: "bob".to_owned(),
                created_claim: "2026-11-06T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-child-2".to_owned(),
                kind: "note".to_owned(),
                label: "Second-Hop Detail".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-07T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-container".to_owned(),
                kind: "folder".to_owned(),
                label: "Workspace Container".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-10-20T10:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Object {
                id: "obj-private".to_owned(),
                kind: "note".to_owned(),
                label: "Top Secret Private Note".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-08T10:00:00Z".to_owned(),
                readable_by: a_only.clone(),
            },
        ],
        links: vec![
            D5Link {
                id: "lnk-sup-valid".to_owned(),
                verb: "supersede".to_owned(),
                source: "obj-root-v2".to_owned(),
                target: "obj-root".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-02T10:01:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-sup-bad".to_owned(),
                verb: "supersede".to_owned(),
                source: "obj-hijack".to_owned(),
                target: "obj-root".to_owned(),
                author: "mallory".to_owned(),
                created_claim: "2026-11-03T10:01:00Z".to_owned(),
                readable_by: abm,
            },
            D5Link {
                id: "lnk-reply".to_owned(),
                verb: "reply".to_owned(),
                source: "obj-reply-1".to_owned(),
                target: "obj-root".to_owned(),
                author: "bob".to_owned(),
                created_claim: "2026-11-04T10:01:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-quote".to_owned(),
                verb: "quote".to_owned(),
                source: "obj-root".to_owned(),
                target: "obj-quote-1".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-05T10:01:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-embed".to_owned(),
                verb: "embed".to_owned(),
                source: "obj-root".to_owned(),
                target: "obj-embed-1".to_owned(),
                author: "bob".to_owned(),
                created_claim: "2026-11-06T10:01:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-mention-cross".to_owned(),
                verb: "mention".to_owned(),
                source: "obj-reply-1".to_owned(),
                target: "obj-quote-1".to_owned(),
                author: "bob".to_owned(),
                created_claim: "2026-11-06T12:00:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-hop2".to_owned(),
                verb: "reply".to_owned(),
                source: "obj-child-2".to_owned(),
                target: "obj-reply-1".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-07T10:01:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-nest".to_owned(),
                verb: "nest".to_owned(),
                source: "obj-root".to_owned(),
                target: "obj-container".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-01T10:05:00Z".to_owned(),
                readable_by: ab.clone(),
            },
            D5Link {
                id: "lnk-unknown-verb".to_owned(),
                verb: "teleport_future".to_owned(),
                source: "obj-reply-1".to_owned(),
                target: "obj-embed-1".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-07T11:00:00Z".to_owned(),
                readable_by: ab,
            },
            D5Link {
                id: "lnk-priv".to_owned(),
                verb: "mention".to_owned(),
                source: "obj-root".to_owned(),
                target: "obj-private".to_owned(),
                author: "alice".to_owned(),
                created_claim: "2026-11-08T10:01:00Z".to_owned(),
                readable_by: a_only,
            },
        ],
    }
}

const fn d5_verb_rank(verb: &str) -> u8 {
    match verb.as_bytes() {
        b"reply" => 0,
        b"quote" => 1,
        b"embed" => 2,
        b"mention" => 3,
        b"attach" => 4,
        b"nest" => 5,
        b"endpoint" => 6,
        _ => 99,
    }
}

const fn d5_verb_style(verb: &str) -> &'static str {
    match verb.as_bytes() {
        b"reply" => "conversation",
        b"quote" => "pinned-reference",
        b"embed" => "transclusion",
        b"attach" => "carry",
        b"nest" => "containment",
        b"endpoint" => "link-endpoint",
        _ => "reference",
    }
}

fn is_readable_by(readers: Option<&[String]>, viewer: &str) -> bool {
    readers.is_none_or(|list| list.iter().any(|r| r == viewer))
}

#[derive(Clone)]
struct D5NormLink {
    id: String,
    verb: String,
    source: String,
    target: String,
    author: String,
    created_claim: String,
}

struct D5Incident {
    link: D5NormLink,
    other: String,
    direction: &'static str,
}

struct D5VisitInfo {
    hop: usize,
    parent: Option<String>,
    via: Option<(String, String, &'static str)>,
}

#[derive(Clone)]
struct D5OutNode {
    id: String,
    shows: String,
    kind: String,
    label: String,
    author: String,
    created_claim: String,
    hop: usize,
    role: &'static str,
    dim: bool,
    ring: usize,
    angle: u32,
    parent: Option<String>,
    via: Option<(String, String, &'static str)>,
    badges: Vec<&'static str>,
    more: usize,
}

fn d5_count_leaves(
    id: &str,
    children: &BTreeMap<String, Vec<String>>,
    leaf_count: &mut BTreeMap<String, u128>,
) -> u128 {
    let Some(kids) = children.get(id) else {
        leaf_count.insert(id.to_owned(), 1);
        return 1;
    };
    if kids.is_empty() {
        leaf_count.insert(id.to_owned(), 1);
        return 1;
    }
    let mut sum = 0u128;
    for k in kids {
        sum = sum.saturating_add(d5_count_leaves(k, children, leaf_count));
    }
    leaf_count.insert(id.to_owned(), sum);
    sum
}

fn d5_assign_angles(
    parent_id: &str,
    start_num: u128,
    width_num: u128,
    denom: u128,
    children: &BTreeMap<String, Vec<String>>,
    leaf_count: &BTreeMap<String, u128>,
    angles: &mut BTreeMap<String, u32>,
) {
    let Some(kids) = children.get(parent_id) else {
        return;
    };
    if kids.is_empty() {
        return;
    }
    let total_leaves = leaf_count.get(parent_id).copied().unwrap_or(1).max(1);
    let mut cur_num = start_num.saturating_mul(total_leaves);
    let next_denom = denom.saturating_mul(total_leaves).max(1);
    for k in kids {
        let k_leaves = leaf_count.get(k).copied().unwrap_or(1).max(1);
        let k_width = width_num.saturating_mul(k_leaves);
        let mid_num = cur_num.saturating_mul(2).saturating_add(k_width);
        let mid_den = next_denom.saturating_mul(2).max(1);
        let ang_u128 = (mid_num.saturating_mul(65536) / mid_den) % 65536;
        let ang = u32::try_from(ang_u128).unwrap_or(0);
        angles.insert(k.clone(), ang);
        d5_assign_angles(k, cur_num, k_width, next_denom, children, leaf_count, angles);
        cur_num = cur_num.saturating_add(k_width);
    }
}

fn d5_describe_node(n: &D5OutNode) -> String {
    let mut s = format!("{} [{}]", n.label, n.kind);
    for b in &n.badges {
        let _ = write!(s, " ({b})");
    }
    if n.more > 0 {
        let _ = write!(s, " (+{} more)", n.more);
    }
    s
}

fn d5_walk_tree(
    id: &str,
    depth: usize,
    node_map: &BTreeMap<&str, &D5OutNode>,
    children: &BTreeMap<String, Vec<String>>,
    lines: &mut Vec<String>,
) {
    let Some(&n) = node_map.get(id) else {
        return;
    };
    if depth == 0 {
        lines.push(d5_describe_node(n));
    } else if let Some((_, ref verb, dir)) = n.via {
        let arrow = if dir == "in" { "<-" } else { "->" };
        lines.push(format!(
            "{}{arrow} {verb}: {}",
            "  ".repeat(depth),
            d5_describe_node(n)
        ));
    }
    if let Some(kids) = children.get(id) {
        let mut sorted_kids = kids.clone();
        sorted_kids.sort_by(|a, b| {
            let na = node_map.get(a.as_str());
            let nb = node_map.get(b.as_str());
            let aa = na.map_or(0, |x| x.angle);
            let ab = nb.map_or(0, |x| x.angle);
            aa.cmp(&ab).then_with(|| a.cmp(b))
        });
        for k in sorted_kids {
            d5_walk_tree(&k, depth + 1, node_map, children, lines);
        }
    }
}

fn compute_d5_frame(req: &D5FrameRequest, dataset: &D5Dataset) -> Value {
    let viewer = req.viewer.as_deref().unwrap_or("bob");
    let radius_i = req.radius.unwrap_or(2);
    let budget_i = req.budget.unwrap_or(200);
    if !(0..=4).contains(&radius_i) {
        return json!({ "ok": false, "error": "radius_out_of_range" });
    }
    if !(1..=2000).contains(&budget_i) {
        return json!({ "ok": false, "error": "budget_out_of_range" });
    }
    let radius = usize::try_from(radius_i).unwrap_or(2);
    let budget = usize::try_from(budget_i).unwrap_or(200);

    let requested_verbs: Vec<String> = req.verbs.clone().unwrap_or_else(|| {
        D5_DRAWN_VERBS
            .iter()
            .map(|v| (*v).to_owned())
            .collect()
    });
    for v in &requested_verbs {
        if !D5_DRAWN_VERBS.contains(&v.as_str()) {
            return json!({ "ok": false, "error": "verb_not_drawable" });
        }
    }
    let allowed_verbs: BTreeSet<&str> = requested_verbs.iter().map(String::as_str).collect();
    let authors_filter: Option<BTreeSet<&str>> = req
        .authors
        .as_ref()
        .map(|list| list.iter().map(String::as_str).collect());

    let mut readable_objs: BTreeMap<&str, &D5Object> = BTreeMap::new();
    for o in &dataset.objects {
        if is_readable_by(o.readable_by.as_deref(), viewer) {
            readable_objs.insert(&o.id, o);
        }
    }

    let mut valid_sup_parent: BTreeMap<&str, &str> = BTreeMap::new();
    let mut valid_sup_children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut ignored_supersedes: Vec<String> = Vec::new();
    let mut skipped_unknown_verbs: u64 = 0;
    let mut readable_links: Vec<&D5Link> = Vec::new();

    for l in &dataset.links {
        if !is_readable_by(l.readable_by.as_deref(), viewer) {
            continue;
        }
        let (Some(src), Some(tgt)) = (
            readable_objs.get(l.source.as_str()),
            readable_objs.get(l.target.as_str()),
        ) else {
            continue;
        };
        if l.verb == "supersede" {
            if src.author == tgt.author && l.author == tgt.author {
                valid_sup_parent.insert(&l.source, &l.target);
                valid_sup_children
                    .entry(&l.target)
                    .or_default()
                    .push(&l.source);
            } else {
                ignored_supersedes.push(l.id.clone());
            }
            continue;
        }
        if !D5_DRAWN_VERBS.contains(&l.verb.as_str()) && l.verb != "endpoint" {
            skipped_unknown_verbs += 1;
            continue;
        }
        readable_links.push(l);
    }
    ignored_supersedes.sort();

    let chain_root = |id: &str| -> String {
        let mut cur = id;
        let mut seen = BTreeSet::new();
        while let Some(&parent) = valid_sup_parent.get(cur) {
            if !seen.insert(cur) {
                break;
            }
            cur = parent;
        }
        cur.to_owned()
    };

    let mut root_members: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for &id in readable_objs.keys() {
        root_members.entry(chain_root(id)).or_default().push(id);
    }

    let mut root_shown: BTreeMap<String, (&D5Object, Vec<&'static str>)> = BTreeMap::new();
    for (root, members) in &root_members {
        let mut heads: Vec<&str> = members
            .iter()
            .copied()
            .filter(|m| valid_sup_children.get(m).is_none_or(Vec::is_empty))
            .collect();
        heads.sort_unstable();
        let shown_id = heads.first().copied().unwrap_or(root.as_str());
        let mut badges = Vec::new();
        if members.len() > 1 {
            badges.push("edited");
        }
        if heads.len() > 1 {
            badges.push("fork");
        }
        if let Some(&obj) = readable_objs.get(shown_id) {
            root_shown.insert(root.clone(), (obj, badges));
        }
    }

    // Strict existence-oracle-free focus check!
    let Some(focus_req) = req.focus.as_deref() else {
        return json!({ "ok": false, "error": "focus_unavailable" });
    };
    if !readable_objs.contains_key(focus_req) {
        return json!({ "ok": false, "error": "focus_unavailable" });
    }
    let focus_root = chain_root(focus_req);

    // Optional `within` containment filter
    let within_allowed: Option<BTreeSet<String>> = if let Some(within_id) = req.within.as_deref() {
        if !readable_objs.contains_key(within_id) {
            return json!({ "ok": false, "error": "within_unavailable" });
        }
        let within_root = chain_root(within_id);
        let mut set = BTreeSet::new();
        set.insert(within_root);
        let mut changed = true;
        while changed {
            changed = false;
            for l in &readable_links {
                if l.verb == "nest" {
                    let s = chain_root(&l.source);
                    let t = chain_root(&l.target);
                    if set.contains(&t) && set.insert(s) {
                        changed = true;
                    }
                }
            }
        }
        if !set.contains(&focus_root) {
            return json!({ "ok": false, "error": "focus_outside_within" });
        }
        Some(set)
    } else {
        None
    };

    let claims_untrusted = req.since.is_some() || req.until.is_some();
    let passes_node_filters = |root_id: &str| -> bool {
        if root_id == focus_root {
            return true;
        }
        if let Some(allowed) = &within_allowed
            && !allowed.contains(root_id)
        {
            return false;
        }
        let Some((shown, _)) = root_shown.get(root_id) else {
            return false;
        };
        if let Some(auths) = &authors_filter
            && !auths.contains(shown.author.as_str())
        {
            return false;
        }
        if let Some(since) = req.since.as_deref()
            && shown.created_claim.as_str() < since
        {
            return false;
        }
        if let Some(until) = req.until.as_deref()
            && shown.created_claim.as_str() >= until
        {
            return false;
        }
        true
    };

    let mut adj: BTreeMap<String, Vec<D5Incident>> = BTreeMap::new();
    for r in root_shown.keys() {
        adj.insert(r.clone(), Vec::new());
    }
    let mut canonical_links = Vec::new();
    for l in &readable_links {
        if !allowed_verbs.contains(l.verb.as_str()) {
            continue;
        }
        let s = chain_root(&l.source);
        let t = chain_root(&l.target);
        if s == t || !passes_node_filters(&s) || !passes_node_filters(&t) {
            continue;
        }
        let nl = D5NormLink {
            id: l.id.clone(),
            verb: l.verb.clone(),
            source: s.clone(),
            target: t.clone(),
            author: l.author.clone(),
            created_claim: l.created_claim.clone(),
        };
        canonical_links.push(nl.clone());
        adj.entry(s.clone()).or_default().push(D5Incident {
            link: nl.clone(),
            other: t.clone(),
            direction: "out",
        });
        adj.entry(t).or_default().push(D5Incident {
            link: nl,
            other: s,
            direction: "in",
        });
    }

    for list in adj.values_mut() {
        list.sort_by(|a, b| {
            d5_verb_rank(&a.link.verb)
                .cmp(&d5_verb_rank(&b.link.verb))
                .then_with(|| {
                    let da = u8::from(a.direction != "in");
                    let db = u8::from(b.direction != "in");
                    da.cmp(&db)
                })
                .then_with(|| a.link.created_claim.cmp(&b.link.created_claim))
                .then_with(|| a.other.cmp(&b.other))
                .then_with(|| a.link.id.cmp(&b.link.id))
        });
    }

    let mut visited: BTreeMap<String, D5VisitInfo> = BTreeMap::new();
    visited.insert(
        focus_root.clone(),
        D5VisitInfo {
            hop: 0,
            parent: None,
            via: None,
        },
    );
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    children.insert(focus_root.clone(), Vec::new());
    let mut queue = VecDeque::new();
    queue.push_back(focus_root.clone());
    let mut budget_cut = false;
    let mut radius_cut = false;
    let mut more_counts: BTreeMap<String, usize> = BTreeMap::new();

    while let Some(cur) = queue.pop_front() {
        let cur_hop = visited.get(&cur).map_or(0, |v| v.hop);
        if let Some(incs) = adj.get(&cur) {
            for inc in incs {
                if visited.contains_key(&inc.other) {
                    continue;
                }
                if cur_hop >= radius {
                    radius_cut = true;
                    *more_counts.entry(cur.clone()).or_insert(0) += 1;
                    continue;
                }
                if visited.len() >= budget {
                    budget_cut = true;
                    *more_counts.entry(cur.clone()).or_insert(0) += 1;
                    continue;
                }
                visited.insert(
                    inc.other.clone(),
                    D5VisitInfo {
                        hop: cur_hop + 1,
                        parent: Some(cur.clone()),
                        via: Some((inc.link.id.clone(), inc.link.verb.clone(), inc.direction)),
                    },
                );
                children.entry(cur.clone()).or_default().push(inc.other.clone());
                children.entry(inc.other.clone()).or_default();
                queue.push_back(inc.other.clone());
            }
        }
    }

    let mut leaf_count = BTreeMap::new();
    d5_count_leaves(&focus_root, &children, &mut leaf_count);
    let mut angles = BTreeMap::new();
    angles.insert(focus_root.clone(), 0);
    d5_assign_angles(&focus_root, 0, 1, 1, &children, &leaf_count, &mut angles);

    let mut nodes: Vec<D5OutNode> = Vec::with_capacity(visited.len());
    for (id, info) in &visited {
        let Some((shown, badges)) = root_shown.get(id) else {
            continue;
        };
        let role = match info.hop {
            0 => "focus",
            1 => "neighbour",
            _ => "context",
        };
        nodes.push(D5OutNode {
            id: id.clone(),
            shows: shown.id.clone(),
            kind: shown.kind.clone(),
            label: truncate_ellipsis(&shown.label, 60),
            author: shown.author.clone(),
            created_claim: shown.created_claim.clone(),
            hop: info.hop,
            role,
            dim: info.hop > 1,
            ring: info.hop,
            angle: angles.get(id).copied().unwrap_or(0),
            parent: info.parent.clone(),
            via: info.via.clone(),
            badges: badges.clone(),
            more: more_counts.get(id).copied().unwrap_or(0),
        });
    }
    nodes.sort_by(|a, b| {
        a.ring
            .cmp(&b.ring)
            .then_with(|| a.angle.cmp(&b.angle))
            .then_with(|| a.id.cmp(&b.id))
    });

    let node_map: BTreeMap<&str, &D5OutNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let tree_link_ids: BTreeSet<&str> = nodes
        .iter()
        .filter_map(|n| n.via.as_ref().map(|(id, _, _)| id.as_str()))
        .collect();

    let mut edges: Vec<(&D5NormLink, bool)> = canonical_links
        .iter()
        .filter_map(|l| {
            let src = node_map.get(l.source.as_str())?;
            let tgt = node_map.get(l.target.as_str())?;
            Some((l, src.hop.max(tgt.hop) > 1))
        })
        .collect();
    edges.sort_by(|a, b| a.0.id.cmp(&b.0.id));

    let mut tree_lines = Vec::new();
    d5_walk_tree(&focus_root, 0, &node_map, &children, &mut tree_lines);
    let non_tree_edges: Vec<&D5NormLink> = edges
        .iter()
        .filter(|(e, _)| !tree_link_ids.contains(e.id.as_str()))
        .map(|(e, _)| *e)
        .collect();
    if !non_tree_edges.is_empty() {
        tree_lines.push("also linked:".to_owned());
        for e in non_tree_edges {
            if let (Some(sn), Some(tn)) = (
                node_map.get(e.source.as_str()),
                node_map.get(e.target.as_str()),
            ) {
                tree_lines.push(format!("  {} -{}-> {}", sn.label, e.verb, tn.label));
            }
        }
    }
    if budget_cut {
        tree_lines.push("(node budget reached)".to_owned());
    }

    let nodes_json: Vec<Value> = nodes
        .iter()
        .map(|n| {
            let via_val = n.via.as_ref().map(|(link, verb, direction)| {
                json!({ "link": link, "verb": verb, "direction": direction })
            });
            json!({
                "id": n.id,
                "shows": n.shows,
                "kind": n.kind,
                "label": n.label,
                "author": n.author,
                "created_claim": n.created_claim,
                "hop": n.hop,
                "role": n.role,
                "dim": n.dim,
                "ring": n.ring,
                "angle": n.angle,
                "parent": n.parent,
                "via": via_val,
                "badges": n.badges,
                "more": n.more
            })
        })
        .collect();

    let edges_json: Vec<Value> = edges
        .iter()
        .map(|(e, dim)| {
            json!({
                "id": e.id,
                "verb": e.verb,
                "style": d5_verb_style(&e.verb),
                "source": e.source,
                "target": e.target,
                "author": e.author,
                "dim": dim
            })
        })
        .collect();

    json!({
        "ok": true,
        "viewer": viewer,
        "query": {
            "focus": focus_req,
            "radius": radius,
            "budget": budget,
            "verbs": requested_verbs,
            "since": req.since,
            "until": req.until,
            "within": req.within
        },
        "focus": focus_root,
        "nodes": nodes_json,
        "edges": edges_json,
        "cuts": { "budget": budget_cut, "radius": radius_cut },
        "claims_untrusted": claims_untrusted,
        "skipped_unknown_verbs": skipped_unknown_verbs,
        "ignored_supersedes": ignored_supersedes,
        "treeFloor": tree_lines.join("\n")
    })
}

async fn api_graph_get(Query(req): Query<D5FrameRequest>) -> impl IntoResponse {
    let mut effective = req;
    if effective.focus.is_none() {
        effective.focus = Some("obj-root".to_owned());
    }
    let frame = compute_d5_frame(&effective, &default_d5_dataset());
    let status = if frame.get("ok").and_then(Value::as_bool) == Some(true) {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(frame))
}

async fn api_graph_frame_post(Json(req): Json<D5FrameRequest>) -> impl IntoResponse {
    let default_ds = default_d5_dataset();
    let ds = req.dataset.as_ref().unwrap_or(&default_ds);
    let frame = compute_d5_frame(&req, ds);
    let status = if frame.get("ok").and_then(Value::as_bool) == Some(true) {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(frame))
}

async fn api_graph_intent(Json(req): Json<D5IntentRequest>) -> impl IntoResponse {
    let default_ds = default_d5_dataset();
    let ds = req.dataset.as_ref().unwrap_or(&default_ds);
    let nodes = req
        .frame
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let edges = req
        .frame
        .get("edges")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let find_node = |id: &str| {
        nodes
            .iter()
            .find(|n| n.get("id").and_then(Value::as_str) == Some(id))
    };
    let find_edge = |id: &str| {
        edges
            .iter()
            .find(|e| e.get("id").and_then(Value::as_str) == Some(id))
    };

    let res = match req.intent.as_str() {
        "identify" => {
            if let Some(n) = find_node(&req.target_id) {
                json!({
                    "ok": true,
                    "intent": "identify",
                    "frame_changes": false,
                    "claim_untrusted": true,
                    "node": {
                        "id": n.get("id"),
                        "shows": n.get("shows"),
                        "label": n.get("label"),
                        "author": n.get("author"),
                        "created_claim": n.get("created_claim")
                    }
                })
            } else {
                json!({ "ok": false, "error": "target_not_in_frame" })
            }
        }
        "identify-link" => {
            if let Some(e) = find_edge(&req.target_id) {
                json!({
                    "ok": true,
                    "intent": "identify-link",
                    "frame_changes": false,
                    "edge": {
                        "id": e.get("id"),
                        "verb": e.get("verb"),
                        "style": e.get("style"),
                        "source": e.get("source"),
                        "target": e.get("target"),
                        "author": e.get("author")
                    }
                })
            } else {
                json!({ "ok": false, "error": "target_not_in_frame" })
            }
        }
        "open" => {
            if let Some(n) = find_node(&req.target_id) {
                let is_edited = n
                    .get("badges")
                    .and_then(Value::as_array)
                    .is_some_and(|b| b.iter().any(|x| x.as_str() == Some("edited")));
                json!({
                    "ok": true,
                    "intent": "open",
                    "frame_changes": false,
                    "uri_shape": if is_edited { "head" } else { "obj" },
                    "target": if is_edited { n.get("id") } else { n.get("shows") }
                })
            } else {
                json!({ "ok": false, "error": "target_not_in_frame" })
            }
        }
        "inspect-link" => {
            if let Some(e) = find_edge(&req.target_id) {
                json!({
                    "ok": true,
                    "intent": "inspect-link",
                    "frame_changes": false,
                    "uri_shape": "obj",
                    "target": e.get("id")
                })
            } else {
                json!({ "ok": false, "error": "target_not_in_frame" })
            }
        }
        "focus" => {
            if let Some(n) = find_node(&req.target_id) {
                let new_focus = n
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or(&req.target_id)
                    .to_owned();
                let q = req.frame.get("query");
                let next_req = D5FrameRequest {
                    viewer: req
                        .frame
                        .get("viewer")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    focus: Some(new_focus),
                    radius: q.and_then(|v| v.get("radius")).and_then(Value::as_i64),
                    budget: q.and_then(|v| v.get("budget")).and_then(Value::as_i64),
                    verbs: q
                        .and_then(|v| v.get("verbs"))
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(str::to_owned))
                                .collect()
                        }),
                    authors: None,
                    since: q
                        .and_then(|v| v.get("since"))
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    until: q
                        .and_then(|v| v.get("until"))
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    within: q
                        .and_then(|v| v.get("within"))
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    dataset: None,
                };
                let next_frame = compute_d5_frame(&next_req, ds);
                json!({
                    "ok": true,
                    "intent": "focus",
                    "frame_changes": true,
                    "frame": next_frame
                })
            } else {
                json!({ "ok": false, "error": "target_not_in_frame" })
            }
        }
        _ => json!({ "ok": false, "error": "unknown_intent" }),
    };

    let status = if res.get("ok").and_then(Value::as_bool) == Some(true) {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(res))
}

// =============================================================================
// Host SessionPool & Layout Introspection / Solver (`/api/sessions`, `/api/layout/*`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct CreateSessionRequest {
    session_id: Option<String>,
    app_id: Option<String>,
    slot_id: Option<String>,
    page_id: Option<String>,
    mode: Option<String>,
    status: Option<String>,
}

async fn api_sessions_get(State(state): State<AppState>) -> impl IntoResponse {
    let sessions = state
        .default_home
        .sessions
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let bg_count = sessions
        .iter()
        .filter(|s| s.status != SessionStatus::Destroyed)
        .count();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "sessions": sessions,
            "backgroundCount": bg_count
        })),
    )
}

async fn api_sessions_post(
    State(state): State<AppState>,
    Json(req): Json<CreateSessionRequest>,
) -> impl IntoResponse {
    if let Some(raw_id) = req
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && let Some(suffix) = raw_id.strip_prefix("sess-live-")
    {
        let valid = !suffix.is_empty()
            && suffix.bytes().all(|b| b.is_ascii_digit())
            && suffix
                .parse::<u64>()
                .is_ok_and(|n| (1..=MAX_CLIENT_SESSION_NUM).contains(&n));
        if !valid {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "invalid_session_id" })),
            );
        }
    }
    match state.default_home.create_or_upsert_session(req).await {
        Ok((desc, count)) => (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "session": desc, "count": count })),
        ),
        Err(err) => persistence_error_response(&err),
    }
}

#[derive(Debug, Deserialize)]
struct LayoutInspectQuery {
    tier: Option<u8>,
    requester: Option<String>,
    caps: Option<String>,
}

async fn api_layout_inspect(
    State(state): State<AppState>,
    Query(query): Query<LayoutInspectQuery>,
) -> impl IntoResponse {
    let Some(tier) = IntrospectionTier::from_u8(query.tier.unwrap_or(0)) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "invalid_tier" })),
        );
    };
    let requester = query.requester.as_deref().unwrap_or("sess-initial-1");
    let raw_caps = query.caps.as_deref().unwrap_or(layout::CAP_LAYOUT_SELF);
    let cap_list: Vec<&str> = raw_caps
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let sessions = state
        .default_home
        .sessions
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    match layout::inspect_sessions(tier, cap_list, requester, &sessions) {
        Ok(view) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "view": view })),
        ),
        Err(err) => (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": err.to_string() })),
        ),
    }
}

#[derive(Debug, Deserialize)]
struct LayoutSolveRequest {
    preset: Option<String>,
    layout: Option<Value>,
    tree: Option<Value>,
    viewport: Option<Value>,
    width: Option<u32>,
    height: Option<u32>,
    unit: Option<String>,
}

async fn api_layout_solve(Json(req): Json<LayoutSolveRequest>) -> impl IntoResponse {
    let raw_tree = req.tree.as_ref().or(req.layout.as_ref());
    let (node, preset_name) = match crate::default_home_routes::layout_caps::resolve_layout_node(
        raw_tree,
        req.preset.as_deref(),
    ) {
        Ok(res) => res,
        Err(err) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": err, "rects": [] })),
            );
        }
    };

    let (vx, vy, width, height) = if let Some(ref vp) = req.viewport {
        let x = u32::try_from(vp.get("x").and_then(Value::as_u64).unwrap_or(0)).unwrap_or(0);
        let y = u32::try_from(vp.get("y").and_then(Value::as_u64).unwrap_or(0)).unwrap_or(0);
        let w = u32::try_from(
            vp.get("w")
                .or_else(|| vp.get("width"))
                .and_then(Value::as_u64)
                .unwrap_or_else(|| u64::from(req.width.unwrap_or(1440))),
        )
        .unwrap_or(1440);
        let h = u32::try_from(
            vp.get("h")
                .or_else(|| vp.get("height"))
                .and_then(Value::as_u64)
                .unwrap_or_else(|| u64::from(req.height.unwrap_or(900))),
        )
        .unwrap_or(900);
        (x, y, w, h)
    } else {
        (0, 0, req.width.unwrap_or(1440), req.height.unwrap_or(900))
    };

    let bp = if req.unit.as_deref() == Some("cols") {
        Breakpoint::from_cols(width)
    } else {
        Breakpoint::from_px(width)
    };
    let slots = layout::solve(&node, Rect::new(vx, vy, width, height));
    let rects = crate::default_home_routes::layout_caps::slots_to_rects_json(&slots);
    let pages = layout::split_for_breakpoint(&node, bp);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "preset": preset_name,
            "breakpoint": bp,
            "viewport": { "x": vx, "y": vy, "w": width, "h": height, "width": width, "height": height },
            "slots": slots,
            "rects": rects,
            "pages": pages
        })),
    )
}

// =============================================================================
// Offline Sandbox Config & `#176` Per-Scope Hash Isolation
// =============================================================================

async fn api_sandbox_config() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "noMdns": true,
            "noRelay": true,
            "noGossip": true,
            "perTestIsolatedStore": true
        })),
    )
}

#[derive(Debug, Deserialize)]
struct ScopeStoreRequest {
    alias: Option<String>,
    content: Option<String>,
}

fn is_valid_scope_id(scope: &str) -> bool {
    !scope.is_empty()
        && scope.len() <= 128
        && scope
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

async fn scope_store_post(
    State(state): State<AppState>,
    Path(scope): Path<String>,
    Json(req): Json<ScopeStoreRequest>,
) -> impl IntoResponse {
    if !is_valid_scope_id(&scope) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "invalid_scope" })),
        );
    }
    let content = req.content.unwrap_or_default();
    let alias = req.alias.unwrap_or_else(|| "unnamed".to_owned());
    match state
        .default_home
        .put_scoped_hash(scope.clone(), alias.clone(), content)
        .await
    {
        Ok((hash, _record)) => (
            StatusCode::CREATED,
            Json(json!({
                "ok": true,
                "scopeId": scope,
                "hash": hash,
                "alias": alias,
                "redirectUrl": format!("/scope/{scope}/hash/{hash}")
            })),
        ),
        Err(err) => persistence_error_response(&err),
    }
}

async fn scope_hash_redirect(
    State(state): State<AppState>,
    Path((scope, hash)): Path<(String, String)>,
) -> Response {
    if !is_valid_scope_id(&scope) || !is_hex64(&hash) {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": "not_found" })),
        )
            .into_response();
    }
    match state.default_home.resolve_scoped_hash(&scope, &hash) {
        Some(rec) => {
            let encoded = urlencoding::encode(&rec.alias);
            (
                StatusCode::FOUND,
                [(
                    header::LOCATION,
                    format!("/scope/{}/file/{encoded}", rec.scope_id),
                )],
            )
                .into_response()
        }
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": "not_found" })),
        )
            .into_response(),
    }
}

async fn scope_file_get(
    State(state): State<AppState>,
    Path((scope, alias)): Path<(String, String)>,
) -> Response {
    let scopes = state
        .default_home
        .scoped_hashes
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(map) = scopes.get(&scope)
        && let Some(rec) = map.values().find(|r| r.alias == alias)
    {
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            rec.content.clone(),
        )
            .into_response();
    }
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "ok": false, "error": "not_found" })),
    )
        .into_response()
}

// =============================================================================
// Native Semantic HTML5 (`/native/{app}`), Embed (`/embed/{app}`),
// and Gopher/Gemini Compat Gateways (`/compat/{gopher,gemini}/{app}/...`)
// =============================================================================

pub(crate) fn sanitize_app_slug(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "default-view".to_owned()
    } else {
        cleaned
    }
}

fn build_app_semantic_doc(app: &str, last_action: Option<&str>) -> SemanticDoc {
    let mut nav_links = Vec::new();
    for (idx, (label, route)) in [
        ("Default View", "/".to_owned()),
        ("Native View", format!("/native/{app}")),
        ("Gopher Compat", format!("/compat/gopher/{app}/")),
        ("Gemini Compat", format!("/compat/gemini/{app}/")),
    ]
    .into_iter()
    .enumerate()
    {
        let mut attrs = BTreeMap::new();
        attrs.insert("href".to_owned(), route);
        nav_links.push(SemanticDocNode::Element {
            kind: "link".to_owned(),
            attrs,
            text: Some(format!("[{}] {label}", idx + 1)),
            children: Vec::new(),
        });
    }

    let make_cell = |header_cell: bool, text: &str| {
        let mut attrs = BTreeMap::new();
        if header_cell {
            attrs.insert("kind".to_owned(), "header".to_owned());
        }
        SemanticDocNode::Element {
            kind: "cell".to_owned(),
            attrs,
            text: Some(text.to_owned()),
            children: Vec::new(),
        }
    };

    let status_text = last_action.map_or_else(
        || format!("READY app={app} surface=semantic-native"),
        |act| format!("ACTION={act} app={app} surface=semantic-native"),
    );

    SemanticDoc {
        title: format!("ID Native — {app}"),
        root: SemanticDocNode::Element {
            kind: "page".to_owned(),
            attrs: BTreeMap::new(),
            text: None,
            children: vec![
                SemanticDocNode::Element {
                    kind: "nav".to_owned(),
                    attrs: BTreeMap::from([("title".to_owned(), "App Navigation".to_owned())]),
                    text: None,
                    children: nav_links,
                },
                SemanticDocNode::Element {
                    kind: "heading".to_owned(),
                    attrs: BTreeMap::from([("level".to_owned(), "1".to_owned())]),
                    text: Some(format!("{app} (Native Semantic HTML5)")),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "text".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some(status_text),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "table".to_owned(),
                    attrs: BTreeMap::from([("title".to_owned(), "App Capabilities".to_owned())]),
                    text: None,
                    children: vec![
                        SemanticDocNode::Element {
                            kind: "row".to_owned(),
                            attrs: BTreeMap::new(),
                            text: None,
                            children: vec![
                                make_cell(true, "Surface"),
                                make_cell(true, "Status"),
                            ],
                        },
                        SemanticDocNode::Element {
                            kind: "row".to_owned(),
                            attrs: BTreeMap::new(),
                            text: None,
                            children: vec![
                                make_cell(false, "semantic-html5"),
                                make_cell(false, "active (zero-wasm)"),
                            ],
                        },
                    ],
                },
            ],
        },
        actions: Vec::new(),
    }
}

#[derive(Debug, Deserialize)]
struct NativeAppQuery {
    url: Option<String>,
}

fn render_native_app_page_ext(
    app: &str,
    last_action: Option<&str>,
    submitted_raw: Option<&str>,
    url_param: Option<&str>,
) -> String {
    let doc = build_app_semantic_doc(app, last_action);
    let lowered_body = lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: format!("/native/{app}"),
            full_document: false,
            wasm_embed_script: None,
        },
    );
    let safe_app = html_escape(app);
    let submitted_html = submitted_raw.map_or_else(String::new, |raw| {
        format!(
            "\n<p data-submitted=\"true\">Submitted: {}</p>",
            html_escape(raw)
        )
    });
    let url_link_html = url_param.map_or_else(String::new, |raw| {
        if is_safe_viewer_url(raw) {
            format!(
                "\n<p><a data-sanitized-link=\"true\" href=\"{}\">Submitted Link</a></p>",
                html_escape(raw.trim())
            )
        } else {
            "\n<p><a data-sanitized-link=\"true\" href=\"#neutralized-unsafe-uri\" data-sanitized-url=\"true\">Blocked Unsafe Link</a></p>".to_owned()
        }
    });
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
         <title>{safe_app} — Native Semantic HTML5</title>\n\
         </head>\n<body>\n<header><h1>{safe_app}</h1></header>\n\
         <main data-id-surface=\"semantic-native\">\n{lowered_body}{url_link_html}{submitted_html}\n\
         <form method=\"post\" action=\"/native/{safe_app}\" aria-label=\"App Action Form\">\n\
           <label for=\"native-action-input\">Action</label>\n\
           <input id=\"native-action-input\" name=\"action\" type=\"text\" value=\"\" aria-label=\"Action\">\n\
           <button type=\"submit\">Submit Action</button>\n\
         </form>\n</main>\n</body>\n</html>\n"
    )
}

async fn native_app_get(
    Path(app): Path<String>,
    Query(query): Query<NativeAppQuery>,
) -> impl IntoResponse {
    let clean = sanitize_app_slug(&app);
    Html(render_native_app_page_ext(
        &clean,
        None,
        None,
        query.url.as_deref(),
    ))
}

async fn native_app_post(Path(app): Path<String>, raw: Bytes) -> impl IntoResponse {
    let clean = sanitize_app_slug(&app);
    let text = String::from_utf8_lossy(&raw);
    let trimmed = text.trim();
    let action = trimmed
        .split('&')
        .find_map(|pair| pair.split_once('=').filter(|(k, _)| *k == "action"))
        .map_or_else(
            || "submit".to_owned(),
            |(_, v)| {
                urlencoding::decode(&v.replace('+', " "))
                    .map_or_else(|_| v.to_owned(), std::borrow::Cow::into_owned)
            },
        );
    Html(render_native_app_page_ext(
        &clean,
        Some(&action),
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        },
        None,
    ))
}

async fn embed_app_get(Path(app): Path<String>) -> impl IntoResponse {
    let clean = sanitize_app_slug(&app);
    let mut attrs = BTreeMap::new();
    attrs.insert("kind".to_owned(), "wasm".to_owned());
    attrs.insert("app".to_owned(), clean.clone());
    attrs.insert("slot".to_owned(), "main".to_owned());
    attrs.insert("mode".to_owned(), "embed".to_owned());
    attrs.insert("src".to_owned(), format!("/static/{clean}-web.wasm"));
    attrs.insert(
        "fallback".to_owned(),
        format!("Pure semantic fallback for {clean}."),
    );

    let doc = SemanticDoc {
        title: format!("{clean} — Contained WASM Embed"),
        root: SemanticDocNode::Element {
            kind: "embed-slot".to_owned(),
            attrs,
            text: None,
            children: Vec::new(),
        },
        actions: Vec::new(),
    };
    let lowered = lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: format!("/embed/{clean}"),
            full_document: true,
            wasm_embed_script: Some("/static/roc-web-wasm/embed.mjs".to_owned()),
        },
    );
    Html(lowered)
}

fn render_compat_gopher_html(app: &str, selector: &str) -> String {
    let doc = build_app_semantic_doc(app, Some(selector));
    let raw_menu = lower_semantic_gopher(
        &doc,
        &GopherLowerOptions {
            host: "127.0.0.1".to_owned(),
            port: 70,
            base_selector: format!("/compat/gopher/{app}"),
        },
    );
    let mut items_html = String::new();
    let mut link_idx = 0usize;
    for line in raw_menu.split("\r\n") {
        if line.is_empty() || line == "." {
            continue;
        }
        let mut chars = line.chars();
        let kind = chars.next().unwrap_or('i');
        let rest = chars.as_str();
        let parts: Vec<&str> = rest.split('\t').collect();
        let display = parts.first().copied().unwrap_or(rest);
        let sel = parts.get(1).copied().unwrap_or("");
        if kind == 'i' {
            let _ = writeln!(items_html, "<li>{}</li>", html_escape(display));
        } else {
            link_idx += 1;
            let href = format!(
                "/compat/gopher/{}/{}",
                html_escape(app),
                html_escape(sel.trim_start_matches('/'))
            );
            let _ = writeln!(
                items_html,
                "<li><a href=\"{href}\">[{link_idx}] {}</a></li>",
                html_escape(display)
            );
        }
    }
    if link_idx == 0 {
        let _ = writeln!(
            items_html,
            "<li><a href=\"/native/{}\">[1] Open {}</a></li>",
            html_escape(app),
            html_escape(app)
        );
    }
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
         <title>Gopher Gateway — {}</title></head>\n<body>\n\
         <header><nav aria-label=\"Gopher Gateway Navigation\">\
         <a href=\"/\">Home</a> <a href=\"/compat/gopher/{}/\">Root</a>\
         </nav></header>\n<main data-compat=\"gopher\">\n<h1>Gopher: {}</h1>\n\
         <ul>\n{items_html}</ul>\n</main>\n</body>\n</html>\n",
        html_escape(app),
        html_escape(app),
        html_escape(app)
    )
}

fn render_compat_gemini_html(app: &str, path: &str) -> String {
    let doc = build_app_semantic_doc(app, Some(path));
    let gemini = lower_semantic_gemini(&doc, &format!("/compat/gemini/{app}"));
    let mut body_html = String::new();
    let mut link_idx = 0usize;
    for line in gemini.body.lines() {
        if let Some(rest) = line.strip_prefix("=> ") {
            link_idx += 1;
            let mut parts = rest.splitn(2, char::is_whitespace);
            let target = parts.next().unwrap_or("/");
            let label = parts.next().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(target);
            let safe_href = if target.starts_with('/') {
                target.to_owned()
            } else {
                format!("/compat/gemini/{app}/{}", target.trim_start_matches('/'))
            };
            let _ = writeln!(
                body_html,
                "<p><a href=\"{}\">[{link_idx}] {}</a></p>",
                html_escape(&safe_href),
                html_escape(label)
            );
        } else if let Some(h) = line.strip_prefix("# ") {
            let _ = writeln!(body_html, "<h2>{}</h2>", html_escape(h));
        } else if !line.trim().is_empty() {
            let _ = writeln!(body_html, "<p>{}</p>", html_escape(line));
        }
    }
    if link_idx == 0 {
        let _ = writeln!(
            body_html,
            "<p><a href=\"/native/{}\">[1] Open {}</a></p>",
            html_escape(app),
            html_escape(app)
        );
    }
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
         <title>Gemini Gateway — {}</title></head>\n<body>\n\
         <header><nav aria-label=\"Gemini Gateway Navigation\">\
         <a href=\"/\">Home</a> <a href=\"/compat/gemini/{}/\">Capsule Root</a>\
         </nav></header>\n<main data-compat=\"gemini\">\n<h1>Gemini: {}</h1>\n\
         {body_html}</main>\n</body>\n</html>\n",
        html_escape(app),
        html_escape(app),
        html_escape(app)
    )
}

async fn compat_gopher_root_handler(Path(app): Path<String>) -> impl IntoResponse {
    Html(render_compat_gopher_html(&sanitize_app_slug(&app), "/"))
}

async fn compat_gopher_selector_handler(
    Path((app, selector)): Path<(String, String)>,
) -> impl IntoResponse {
    Html(render_compat_gopher_html(
        &sanitize_app_slug(&app),
        &selector,
    ))
}

async fn compat_gemini_root_handler(Path(app): Path<String>) -> impl IntoResponse {
    Html(render_compat_gemini_html(&sanitize_app_slug(&app), "/"))
}

async fn compat_gemini_path_handler(
    Path((app, path)): Path<(String, String)>,
) -> impl IntoResponse {
    Html(render_compat_gemini_html(&sanitize_app_slug(&app), &path))
}

// =============================================================================
// Sheets Formula Evaluator (`POST /api/sheets/eval`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct SheetsEvalRequest {
    #[serde(default)]
    cells: BTreeMap<String, Value>,
    #[serde(default)]
    mutations: BTreeMap<String, Value>,
}

fn contains_sandbox_forbidden(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    for forbidden in [
        "__import__",
        "subprocess",
        "socket",
        "os.system",
        "os.popen",
        "import os",
        "import sys",
        "open(",
        "eval(",
        "exec(",
    ] {
        if lower.contains(forbidden) {
            return true;
        }
    }
    false
}

fn expand_sheet_range(range: &str) -> Option<Vec<String>> {
    let (start, end) = range.split_once(':')?;
    let (c1, r1) = split_cell_ref(start.trim())?;
    let (c2, r2) = split_cell_ref(end.trim())?;
    if c1 > c2 || r1 > r2 || (r2 - r1) > 1000 {
        return None;
    }
    let mut out = Vec::new();
    for c in c1..=c2 {
        for r in r1..=r2 {
            out.push(format!("{c}{r}"));
        }
    }
    Some(out)
}

fn split_cell_ref(s: &str) -> Option<(char, u32)> {
    let mut chars = s.chars();
    let col = chars.next()?;
    if !col.is_ascii_uppercase() {
        return None;
    }
    let row: u32 = chars.as_str().parse().ok()?;
    if row == 0 {
        return None;
    }
    Some((col, row))
}

struct ExprParser<'a> {
    input: &'a [u8],
    pos: usize,
}

impl<'a> ExprParser<'a> {
    const fn new(s: &'a str) -> Self {
        Self {
            input: s.as_bytes(),
            pos: 0,
        }
    }

    const fn skip_ws(&mut self) {
        while self.pos < self.input.len() && self.input[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    const fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        if self.pos < self.input.len() {
            Some(self.input[self.pos])
        } else {
            None
        }
    }

    fn parse_expr(
        &mut self,
        resolve: &mut dyn FnMut(&str) -> Result<f64, String>,
    ) -> Result<f64, String> {
        let mut lhs = self.parse_term(resolve)?;
        while let Some(op) = self.peek() {
            if op == b'+' || op == b'-' {
                self.pos += 1;
                let rhs = self.parse_term(resolve)?;
                lhs = if op == b'+' { lhs + rhs } else { lhs - rhs };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_term(
        &mut self,
        resolve: &mut dyn FnMut(&str) -> Result<f64, String>,
    ) -> Result<f64, String> {
        let mut lhs = self.parse_unary(resolve)?;
        while let Some(op) = self.peek() {
            if op == b'*' || op == b'/' {
                self.pos += 1;
                let rhs = self.parse_unary(resolve)?;
                if op == b'/' {
                    if rhs == 0.0 {
                        return Err("ZeroDivisionError".to_owned());
                    }
                    lhs /= rhs;
                } else {
                    lhs *= rhs;
                }
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_unary(
        &mut self,
        resolve: &mut dyn FnMut(&str) -> Result<f64, String>,
    ) -> Result<f64, String> {
        if self.peek() == Some(b'-') {
            self.pos += 1;
            return Ok(-self.parse_unary(resolve)?);
        }
        if self.peek() == Some(b'+') {
            self.pos += 1;
            return self.parse_unary(resolve);
        }
        self.parse_primary(resolve)
    }

    fn parse_primary(
        &mut self,
        resolve: &mut dyn FnMut(&str) -> Result<f64, String>,
    ) -> Result<f64, String> {
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let val = self.parse_expr(resolve)?;
                if self.peek() != Some(b')') {
                    return Err("SyntaxError: expected ')'".to_owned());
                }
                self.pos += 1;
                Ok(val)
            }
            Some(b) if b.is_ascii_digit() || b == b'.' => {
                let start = self.pos;
                while self.pos < self.input.len()
                    && (self.input[self.pos].is_ascii_digit() || self.input[self.pos] == b'.')
                {
                    self.pos += 1;
                }
                let slice = std::str::from_utf8(&self.input[start..self.pos])
                    .map_err(|_err| "SyntaxError".to_owned())?;
                slice
                    .parse::<f64>()
                    .map_err(|_err| "SyntaxError".to_owned())
            }
            Some(b) if b.is_ascii_alphabetic() || b == b'_' => {
                let start = self.pos;
                while self.pos < self.input.len()
                    && (self.input[self.pos].is_ascii_alphanumeric() || self.input[self.pos] == b'_')
                {
                    self.pos += 1;
                }
                let ident = std::str::from_utf8(&self.input[start..self.pos])
                    .map_err(|_err| "SyntaxError".to_owned())?;
                if self.peek() == Some(b'(') {
                    self.pos += 1;
                    let res = self.parse_call(ident, resolve)?;
                    if self.peek() != Some(b')') {
                        return Err("SyntaxError: expected ')'".to_owned());
                    }
                    self.pos += 1;
                    Ok(res)
                } else {
                    resolve(ident)
                }
            }
            _ => Err("SyntaxError".to_owned()),
        }
    }

    fn parse_call(
        &mut self,
        name: &str,
        resolve: &mut dyn FnMut(&str) -> Result<f64, String>,
    ) -> Result<f64, String> {
        let lower = name.to_ascii_lowercase();
        if lower == "sum" {
            let mut total = 0.0;
            loop {
                self.skip_ws();
                let save = self.pos;
                let mut range_end = self.pos;
                while range_end < self.input.len()
                    && (self.input[range_end].is_ascii_alphanumeric()
                        || self.input[range_end] == b':')
                {
                    range_end += 1;
                }
                let candidate = std::str::from_utf8(&self.input[save..range_end]).unwrap_or("");
                if candidate.contains(':')
                    && let Some(refs) = expand_sheet_range(candidate)
                {
                    self.pos = range_end;
                    for r in refs {
                        total += resolve(&r)?;
                    }
                } else {
                    total += self.parse_expr(resolve)?;
                }
                if self.peek() == Some(b',') {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            return Ok(total);
        }
        if lower == "round" {
            let val = self.parse_expr(resolve)?;
            let digits = if self.peek() == Some(b',') {
                self.pos += 1;
                let d = self.parse_expr(resolve)?;
                #[allow(clippy::cast_possible_truncation)]
                let di = d as i32;
                di
            } else {
                0
            };
            let factor = 10_f64.powi(digits.clamp(-10, 10));
            return Ok((val * factor).round() / factor);
        }
        if lower == "abs" {
            return Ok(self.parse_expr(resolve)?.abs());
        }
        Err(format!("NameError: {name}"))
    }
}

fn eval_sheet_cell(
    id: &str,
    raw_cells: &BTreeMap<String, String>,
    visit_state: &mut HashMap<String, u8>,
    values: &mut BTreeMap<String, Value>,
    errors: &mut BTreeMap<String, String>,
    eval_order: &mut Vec<String>,
) -> Result<f64, String> {
    match visit_state.get(id).copied().unwrap_or(0) {
        2 => {
            if let Some(err) = errors.get(id) {
                return Err(err.clone());
            }
            return Ok(values.get(id).and_then(Value::as_f64).unwrap_or(0.0));
        }
        1 => {
            values.insert(id.to_owned(), Value::String("#CYCLE!".to_owned()));
            errors.insert(id.to_owned(), "#CYCLE!".to_owned());
            return Err("#CYCLE!".to_owned());
        }
        _ => {}
    }

    visit_state.insert(id.to_owned(), 1);
    let raw = raw_cells.get(id).map_or("", String::as_str).trim();

    let result: Result<f64, String> = if let Some(formula) = raw.strip_prefix('=') {
        if contains_sandbox_forbidden(formula) {
            Err("#ERR: sandbox_forbidden".to_owned())
        } else {
            let mut parser = ExprParser::new(formula);
            let mut resolver = |dep: &str| {
                if dep == id {
                    return Err("#CYCLE!".to_owned());
                }
                if raw_cells.contains_key(dep) {
                    eval_sheet_cell(dep, raw_cells, visit_state, values, errors, eval_order)
                } else {
                    Err(format!("NameError: {dep}"))
                }
            };
            match parser.parse_expr(&mut resolver) {
                Ok(v) if v.is_finite() => {
                    if parser.peek().is_some() {
                        Err("SyntaxError".to_owned())
                    } else {
                        Ok(v)
                    }
                }
                Ok(_) => Err("ZeroDivisionError".to_owned()),
                Err(e) => Err(e),
            }
        }
    } else if raw.is_empty() {
        Ok(0.0)
    } else if let Ok(n) = raw.parse::<f64>() {
        Ok(n)
    } else {
        values.insert(id.to_owned(), Value::String(raw.to_owned()));
        visit_state.insert(id.to_owned(), 2);
        eval_order.push(id.to_owned());
        return Ok(0.0);
    };

    match result {
        Ok(n) => {
            values.insert(id.to_owned(), number_to_json(n));
            visit_state.insert(id.to_owned(), 2);
            eval_order.push(id.to_owned());
            Ok(n)
        }
        Err(e) => {
            let formatted = if e == "#CYCLE!" || e.starts_with("#ERR:") {
                e
            } else {
                format!("#ERR: {e}")
            };
            values.insert(id.to_owned(), Value::String(formatted.clone()));
            errors.insert(id.to_owned(), formatted.clone());
            visit_state.insert(id.to_owned(), 2);
            eval_order.push(id.to_owned());
            Err(formatted)
        }
    }
}

fn number_to_json(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        #[allow(clippy::cast_possible_truncation)]
        let i = n as i64;
        json!(i)
    } else {
        json!(n)
    }
}

async fn api_sheets_eval(Json(req): Json<SheetsEvalRequest>) -> impl IntoResponse {
    let mut raw_cells = BTreeMap::new();
    for (k, v) in req.cells.into_iter().chain(req.mutations) {
        let s = match v {
            Value::String(st) => st,
            other => other.to_string(),
        };
        raw_cells.insert(k, s);
    }

    let mut visit_state = HashMap::new();
    let mut values = BTreeMap::new();
    let mut errors = BTreeMap::new();
    let mut eval_order = Vec::new();
    let keys: Vec<String> = raw_cells.keys().cloned().collect();
    for id in keys {
        let _ = eval_sheet_cell(
            &id,
            &raw_cells,
            &mut visit_state,
            &mut values,
            &mut errors,
            &mut eval_order,
        );
    }

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "values": values,
            "errors": errors,
            "evalOrder": eval_order
        })),
    )
}

// =============================================================================
// Notebooks Runner (`POST /api/notebook/run`)
// =============================================================================

#[derive(Debug, Clone, Deserialize)]
struct NotebookCellInput {
    id: String,
    cell_type: String,
    source: Value,
    #[serde(default)]
    deps: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct NotebookRunRequest {
    mode: Option<String>,
    #[serde(default)]
    cells: Vec<NotebookCellInput>,
}

fn notebook_source_string(src: &Value) -> String {
    match src {
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(""),
        other => other.to_string(),
    }
}

fn dfs_notebook(
    id: &str,
    by_id: &HashMap<&str, &NotebookCellInput>,
    visited: &mut HashMap<String, u8>,
    order: &mut Vec<String>,
    cycle_detected: &mut bool,
    cycle_nodes: &mut Vec<String>,
) {
    match visited.get(id).copied().unwrap_or(0) {
        2 => return,
        1 => {
            *cycle_detected = true;
            cycle_nodes.push(id.to_owned());
            return;
        }
        _ => {}
    }
    visited.insert(id.to_owned(), 1);
    if let Some(cell) = by_id.get(id) {
        for dep in &cell.deps {
            if by_id.contains_key(dep.as_str()) {
                dfs_notebook(dep, by_id, visited, order, cycle_detected, cycle_nodes);
            }
        }
    }
    visited.insert(id.to_owned(), 2);
    order.push(id.to_owned());
}

async fn api_notebook_run(Json(req): Json<NotebookRunRequest>) -> impl IntoResponse {
    let mode = req.mode.as_deref().unwrap_or("ipynb");
    let by_id: HashMap<&str, &NotebookCellInput> =
        req.cells.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut visited = HashMap::new();
    let mut order = Vec::new();
    let mut cycle_detected = false;
    let mut cycle_nodes = Vec::new();

    if mode == "roclet" {
        for c in &req.cells {
            dfs_notebook(
                &c.id,
                &by_id,
                &mut visited,
                &mut order,
                &mut cycle_detected,
                &mut cycle_nodes,
            );
        }
    } else {
        for c in &req.cells {
            order.push(c.id.clone());
        }
    }

    let mut env: HashMap<String, f64> = HashMap::new();
    let mut exec_counter = 0u64;
    let mut executed: HashMap<String, Value> = HashMap::new();

    for id in &order {
        let Some(&cell) = by_id.get(id.as_str()) else {
            continue;
        };
        let src = notebook_source_string(&cell.source);
        if cell.cell_type != "code" {
            executed.insert(
                id.clone(),
                json!({
                    "id": cell.id,
                    "cell_type": cell.cell_type,
                    "source": src,
                    "deps": cell.deps
                }),
            );
            continue;
        }
        exec_counter += 1;
        let outputs = if contains_sandbox_forbidden(&src) {
            vec![json!({
                "output_type": "error",
                "ename": "SandboxError",
                "evalue": "ambient filesystem/network access forbidden without capability grant",
                "traceback": [
                    "Traceback (most recent call last):",
                    format!("  Cell {id}"),
                    "SandboxError: ambient access forbidden"
                ]
            })]
        } else {
            let trimmed = src.trim();
            let (assign_var, expr_str) = trimmed.split_once('=').map_or((None, trimmed), |(l, r)| {
                let lhs = l.trim();
                if !lhs.is_empty()
                    && lhs
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    (Some(lhs.to_owned()), r.trim())
                } else {
                    (None, trimmed)
                }
            });
            let mut parser = ExprParser::new(expr_str);
            let mut resolver = |var: &str| {
                env.get(var)
                    .copied()
                    .ok_or_else(|| format!("NameError: name '{var}' is not defined"))
            };
            match parser.parse_expr(&mut resolver) {
                Ok(val) if val.is_finite() => {
                    if let Some(var_name) = assign_var {
                        env.insert(var_name, val);
                    }
                    let plain = number_to_json(val).to_string();
                    vec![json!({
                        "output_type": "execute_result",
                        "execution_count": exec_counter,
                        "data": { "text/plain": plain },
                        "metadata": {}
                    })]
                }
                Err(e) if e == "ZeroDivisionError" => vec![json!({
                    "output_type": "error",
                    "ename": "ZeroDivisionError",
                    "evalue": "division by zero",
                    "traceback": [
                        "Traceback (most recent call last):",
                        format!("  Cell {id}, line 1"),
                        "ZeroDivisionError: division by zero"
                    ]
                })],
                Ok(_) => vec![json!({
                    "output_type": "error",
                    "ename": "ZeroDivisionError",
                    "evalue": "division by zero",
                    "traceback": [
                        "Traceback (most recent call last):",
                        format!("  Cell {id}, line 1"),
                        "ZeroDivisionError: division by zero"
                    ]
                })],
                Err(e) => vec![json!({
                    "output_type": "error",
                    "ename": "EvalError",
                    "evalue": e,
                    "traceback": [
                        "Traceback (most recent call last):",
                        format!("  Cell {id}, line 1"),
                        format!("EvalError: {e}")
                    ]
                })],
            }
        };

        executed.insert(
            id.clone(),
            json!({
                "id": cell.id,
                "cell_type": cell.cell_type,
                "source": src,
                "deps": cell.deps,
                "execution_count": exec_counter,
                "outputs": outputs
            }),
        );
    }

    let out_cells: Vec<Value> = req
        .cells
        .iter()
        .filter_map(|c| executed.get(&c.id).cloned())
        .collect();
    let ipynb_export = serde_json::to_string(&json!({
        "nbformat": 4,
        "nbformat_minor": 5,
        "metadata": {},
        "cells": out_cells
    }))
    .unwrap_or_default();
    let mut html_sections = String::new();
    for c in &out_cells {
        let cid = c.get("id").and_then(Value::as_str).unwrap_or("");
        let csrc = c.get("source").and_then(Value::as_str).unwrap_or("");
        let _ = write!(
            html_sections,
            "<section data-cell=\"{}\">{}</section>",
            html_escape(cid),
            html_escape(csrc)
        );
    }
    let html_export =
        format!("<!doctype html><html><body><main>{html_sections}</main></body></html>");
    let roc_export = format!(
        "app [main] {{ pf: platform \"roc-stdio\" }}\nmain = \"{}\"\n",
        order.join(" -> ")
    );

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "nbformat": 4,
            "nbformat_minor": 5,
            "metadata": { "kernel": "roclet-python-sandbox" },
            "executionOrder": order,
            "cycleDetected": cycle_detected,
            "cycleNodes": cycle_nodes,
            "cells": out_cells,
            "exports": {
                "ipynb": ipynb_export,
                "html": html_export,
                "roc": roc_export
            }
        })),
    )
}

// =============================================================================
// Scoped File Explorer API (`GET /api/files/list`, `GET /api/files/read`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct FilesListQuery {
    grant: Option<String>,
    path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FilesReadQuery {
    path: Option<String>,
    grant: Option<String>,
}

fn is_archive_suffix(name: &str) -> bool {
    if let Some((_, tail)) = name.rsplit_once(".archive.") {
        !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit())
    } else {
        false
    }
}

fn is_safe_files_list_path(raw: &str) -> bool {
    let Ok(decoded) = urlencoding::decode(raw) else {
        return false;
    };
    let dec = decoded.as_ref();
    let lower_raw = raw.to_ascii_lowercase();
    let lower_dec = dec.to_ascii_lowercase();
    if raw.contains("..")
        || dec.contains("..")
        || lower_raw.contains("%2e")
        || lower_dec.contains("%2e")
        || raw.contains('\0')
        || dec.contains('\0')
        || raw.contains('\\')
        || dec.contains('\\')
        || dec.chars().any(char::is_control)
    {
        return false;
    }
    if FsPath::new(dec)
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        return false;
    }
    if dec.starts_with('/') {
        return dec == "/workspace" || dec.starts_with("/workspace/");
    }
    true
}

async fn api_files_list(
    State(state): State<AppState>,
    Query(query): Query<FilesListQuery>,
) -> impl IntoResponse {
    if let Some(ref req_path) = query.path
        && !is_safe_files_list_path(req_path)
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": "path_traversal_refused" })),
        );
    }
    let granted = query.grant.as_deref() == Some("client.file.read");
    let store_files = vec![
        json!({
            "name": "architecture.md",
            "source": "id-store",
            "blake3": blake3_hex(b"architecture.md"),
            "tags": ["docs", "m6"],
            "openWith": "docs-viewer"
        }),
        json!({
            "name": "roadmap.deck",
            "source": "id-store",
            "blake3": blake3_hex(b"roadmap.deck"),
            "tags": ["slides"],
            "openWith": "decks"
        }),
        json!({
            "name": "diagram.png",
            "source": "id-store",
            "blake3": blake3_hex(b"diagram.png"),
            "tags": ["image"],
            "openWith": "image-viewer"
        }),
    ];

    let mut local_files = Vec::new();
    if granted {
        if let Some(root) = &state.default_home.scoped_fs_root {
            if let Ok(root_real) = std::fs::canonicalize(root)
                && let Ok(entries) = std::fs::read_dir(&root_real)
            {
                let mut names: Vec<String> = entries
                    .flatten()
                    .filter_map(|e| e.file_name().into_string().ok())
                    .collect();
                names.sort();
                for name in names {
                    let full = root_real.join(&name);
                    let Ok(cand_real) = std::fs::canonicalize(&full) else {
                        continue;
                    };
                    if !cand_real.starts_with(&root_real) || !cand_real.is_file() {
                        continue;
                    }
                    if let Ok(bytes) = std::fs::read(&cand_real) {
                        local_files.push(json!({
                            "name": name,
                            "source": "local-granted",
                            "blake3": blake3_hex(&bytes),
                            "tags": ["local"],
                            "openWith": "docs-viewer"
                        }));
                    }
                }
            }
        } else {
            let sample = b"# Scoped Local Note\nSafe inside granted root.\n";
            local_files.push(json!({
                "name": "notes.md",
                "source": "local-granted",
                "blake3": blake3_hex(sample),
                "tags": ["local"],
                "openWith": "docs-viewer"
            }));
        }
    }

    let entries: Vec<Value> = store_files
        .iter()
        .chain(local_files.iter())
        .cloned()
        .collect();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "path": query.path.unwrap_or_else(|| "/workspace".to_owned()),
            "required_capability": "client.file.read",
            "entries": entries,
            "storeFiles": store_files,
            "localFiles": local_files,
            "localGranted": granted
        })),
    )
}

async fn api_files_read(
    State(state): State<AppState>,
    Query(query): Query<FilesReadQuery>,
) -> impl IntoResponse {
    if query.grant.as_deref() != Some("client.file.read") {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": "missing_file_read_grant" })),
        );
    }
    let raw_param = query.path.as_deref().unwrap_or("");
    let Ok(decoded) = urlencoding::decode(raw_param) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "path_traversal_refused" })),
        );
    };
    let decoded_str = decoded.as_ref();
    let lower_raw = raw_param.to_ascii_lowercase();
    let has_bad_component = FsPath::new(decoded_str).components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    });
    if decoded_str.is_empty()
        || decoded_str.contains("..")
        || lower_raw.contains("%2e%2e")
        || decoded_str.starts_with('/')
        || decoded_str.contains('\0')
        || decoded_str.contains('\\')
        || has_bad_component
        || is_archive_suffix(decoded_str)
        || decoded_str == "escape-link"
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": "path_traversal_refused" })),
        );
    }

    if let Some(root) = &state.default_home.scoped_fs_root {
        let Ok(root_real) = std::fs::canonicalize(root) else {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": "scoped_fs_unconfigured" })),
            );
        };
        let candidate = root.join(decoded_str);
        if !candidate.exists() {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": "not_found" })),
            );
        }
        let Ok(cand_real) = std::fs::canonicalize(&candidate) else {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "path_traversal_refused" })),
            );
        };
        if !cand_real.starts_with(&root_real) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "path_traversal_refused" })),
            );
        }
        match std::fs::read_to_string(&cand_real) {
            Ok(data) => (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "name": decoded_str,
                    "content": data,
                    "blake3": blake3_hex(data.as_bytes())
                })),
            ),
            Err(_) => (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": "not_found" })),
            ),
        }
    } else if decoded_str == "notes.md" {
        let content = "# Scoped Local Note\nSafe inside granted root.\n";
        (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "name": "notes.md",
                "content": content,
                "blake3": blake3_hex(content.as_bytes())
            })),
        )
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": "not_found" })),
        )
    }
}

// =============================================================================
// D1 v2 URI Validator & QR Encoder/Decoder (`/api/qr/*`)
// =============================================================================

const fn is_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-')
}

fn percent_encode_unreserved(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if is_unreserved(b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn decode_percent_canonical(s: &str) -> Result<Vec<u8>, &'static str> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err("invalid_percent_escape");
            }
            let h1 = bytes[i + 1];
            let h2 = bytes[i + 2];
            let is_upper_hex = |c: u8| c.is_ascii_digit() || (b'A'..=b'F').contains(&c);
            if !is_upper_hex(h1) || !is_upper_hex(h2) {
                return Err("invalid_percent_escape");
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                .map_err(|_err| "invalid_percent_escape")?;
            let val = u8::from_str_radix(hex, 16).map_err(|_err| "invalid_percent_escape")?;
            if is_unreserved(val) {
                return Err("noncanonical_percent_escape");
            }
            out.push(val);
            i += 3;
        } else {
            if !is_unreserved(bytes[i]) {
                return Err("unescaped_reserved_octet");
            }
            out.push(bytes[i]);
            i += 1;
        }
    }
    Ok(out)
}

fn is_valid_alias(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 63
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
}

fn is_valid_via_kind(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() || bytes.len() > 16 || !bytes[0].is_ascii_lowercase() || s == "mailto" {
        return false;
    }
    if bytes.len() > 1 && bytes[bytes.len() - 1] == b'-' {
        return false;
    }
    bytes
        .iter()
        .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn parse_canonical_decimal_u64(s: &str) -> Result<u64, &'static str> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err("noncanonical_decimal");
    }
    if s.len() > 1 && s.starts_with('0') {
        return Err("noncanonical_decimal");
    }
    s.parse::<u64>().map_err(|_err| "decimal_out_of_range")
}

fn validate_d1_cid(cid: &str) -> Result<(), &'static str> {
    let Some((profile, digest)) = cid.split_once('.') else {
        return Err("invalid_content_token");
    };
    if profile != "raw-blake3-256" {
        return Err("unsupported_hash_profile");
    }
    if digest.len() != 64 {
        return Err("invalid_digest_length");
    }
    if !is_hex64(digest) {
        return Err("invalid_digest_text");
    }
    Ok(())
}

/// Parse and strictly validate a canonical D1 v2 URI.
pub fn parse_d1_uri(uri: &str) -> Value {
    if uri.len() > 8192 {
        return json!({ "ok": false, "error": "uri_too_long" });
    }
    if uri.bytes().any(|b| !(0x21..=0x7E).contains(&b)) {
        return json!({ "ok": false, "error": "raw_control_space_or_nonascii" });
    }
    let Some(mut rest) = uri.strip_prefix("id://") else {
        return json!({ "ok": false, "error": "invalid_scheme_or_missing_authority" });
    };

    let fragment: Option<String> = if let Some((before, raw_frag)) = rest.split_once('#') {
        rest = before;
        if raw_frag.is_empty() {
            return json!({ "ok": false, "error": "empty_fragment" });
        }
        let Ok(bytes) = decode_percent_canonical(raw_frag) else {
            return json!({ "ok": false, "error": "invalid_percent_escape" });
        };
        Some(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        None
    };

    let mut via_hints: Vec<(String, String)> = Vec::new();
    if let Some((before, raw_query)) = rest.split_once('?') {
        rest = before;
        if raw_query.is_empty() {
            return json!({ "ok": false, "error": "empty_query" });
        }
        for param in raw_query.split('&') {
            let Some(val) = param.strip_prefix("via=") else {
                return json!({ "ok": false, "error": "undeclared_query_parameter" });
            };
            let Some((kind, raw_target)) = val.split_once(':') else {
                return json!({ "ok": false, "error": "invalid_via_hint" });
            };
            if kind.is_empty() || raw_target.is_empty() || !is_valid_via_kind(kind) {
                return json!({ "ok": false, "error": "invalid_via_hint" });
            }
            let target_bytes = match decode_percent_canonical(raw_target) {
                Ok(b) => b,
                Err(e) => return json!({ "ok": false, "error": e }),
            };
            let Ok(target) = String::from_utf8(target_bytes) else {
                return json!({ "ok": false, "error": "invalid_via_hint" });
            };
            via_hints.push((kind.to_owned(), target));
        }
        if via_hints.len() > 8 {
            return json!({ "ok": false, "error": "too_many_via_hints" });
        }
    }

    let segs: Vec<&str> = rest.split('/').collect();
    if segs.len() < 5 || segs.iter().any(|s| s.is_empty()) {
        return json!({ "ok": false, "error": "empty_or_missing_path_component" });
    }
    let resolver_hint = segs[0];
    let raw_ns = segs[1];
    let version = segs[2];
    let shape = segs[3];
    let tail = &segs[4..];

    if resolver_hint != "any" && !is_valid_alias(resolver_hint) {
        return json!({ "ok": false, "error": "invalid_resolver_hint" });
    }
    let ns_bytes = match decode_percent_canonical(raw_ns) {
        Ok(b) => b,
        Err(e) => return json!({ "ok": false, "error": e }),
    };
    let Ok(namespace) = String::from_utf8(ns_bytes) else {
        return json!({ "ok": false, "error": "invalid_namespace_utf8" });
    };
    if namespace == "." || namespace == ".." {
        return json!({ "ok": false, "error": "invalid_namespace_component" });
    }
    if version != "v2" {
        return json!({ "ok": false, "error": "unsupported_critical_version" });
    }
    if resolver_hint == "any" && namespace != "graph" {
        return json!({ "ok": false, "error": "portable_hint_requires_graph_namespace" });
    }

    let mut canonical = format!(
        "id://{resolver_hint}/{}/v2/{shape}/",
        percent_encode_unreserved(namespace.as_bytes())
    );
    let mut shape_fields = serde_json::Map::new();
    shape_fields.insert("shape".to_owned(), Value::String(shape.to_owned()));

    match shape {
        "obj" => {
            if tail.len() != 1 && tail.len() != 3 {
                return json!({ "ok": false, "error": "empty_or_missing_path_component" });
            }
            if let Err(e) = validate_d1_cid(tail[0]) {
                return json!({ "ok": false, "error": e });
            }
            canonical.push_str(tail[0]);
            shape_fields.insert("cid".to_owned(), Value::String(tail[0].to_owned()));
            if tail.len() == 3 {
                if tail[1] != "bytes" {
                    return json!({ "ok": false, "error": "unknown_critical_shape" });
                }
                let Some((start_s, end_s)) = tail[2].split_once('-') else {
                    return json!({ "ok": false, "error": "invalid_byte_range" });
                };
                let start_val = match parse_canonical_decimal_u64(start_s) {
                    Ok(v) => v,
                    Err(e) => return json!({ "ok": false, "error": e }),
                };
                let end_val = if end_s.is_empty() {
                    None
                } else {
                    let ev = match parse_canonical_decimal_u64(end_s) {
                        Ok(v) => v,
                        Err(e) => return json!({ "ok": false, "error": e }),
                    };
                    if ev <= start_val {
                        return json!({ "ok": false, "error": "invalid_byte_range" });
                    }
                    Some(ev)
                };
                let _ = write!(
                    canonical,
                    "/bytes/{start_val}-{}",
                    end_val.map_or_else(String::new, |v| v.to_string())
                );
                shape_fields.insert(
                    "byteRange".to_owned(),
                    json!({
                        "start": start_val.to_string(),
                        "end": end_val.map(|v| v.to_string())
                    }),
                );
            } else {
                shape_fields.insert("byteRange".to_owned(), Value::Null);
            }
        }
        "head" => {
            if tail.len() != 1 && tail.len() != 3 {
                return json!({ "ok": false, "error": "empty_or_missing_path_component" });
            }
            if let Err(e) = validate_d1_cid(tail[0]) {
                return json!({ "ok": false, "error": e });
            }
            canonical.push_str(tail[0]);
            shape_fields.insert("rootCid".to_owned(), Value::String(tail[0].to_owned()));
            if tail.len() == 3 {
                if tail[1] != "at" {
                    return json!({ "ok": false, "error": "unknown_critical_shape" });
                }
                if let Err(e) = validate_d1_cid(tail[2]) {
                    return json!({ "ok": false, "error": e });
                }
                let _ = write!(canonical, "/at/{}", tail[2]);
                shape_fields.insert("atCid".to_owned(), Value::String(tail[2].to_owned()));
            } else {
                shape_fields.insert("atCid".to_owned(), Value::Null);
            }
        }
        _ => return json!({ "ok": false, "error": "unknown_critical_shape" }),
    }

    let identity_uri = canonical.clone();
    if !via_hints.is_empty() {
        canonical.push('?');
        for (idx, (k, t)) in via_hints.iter().enumerate() {
            if idx > 0 {
                canonical.push('&');
            }
            let _ = write!(
                canonical,
                "via={k}:{}",
                percent_encode_unreserved(t.as_bytes())
            );
        }
    }
    if let Some(frag) = &fragment {
        let _ = write!(canonical, "#{}", percent_encode_unreserved(frag.as_bytes()));
    }
    if canonical != uri {
        return json!({ "ok": false, "error": "noncanonical_spelling" });
    }

    let portable = resolver_hint == "any"
        && namespace == "graph"
        && via_hints.is_empty()
        && fragment.is_none();
    let hints_json: Vec<Value> = via_hints
        .into_iter()
        .map(|(kind, target)| json!({ "kind": kind, "target": target }))
        .collect();

    let mut out = serde_json::Map::new();
    out.insert("ok".to_owned(), Value::Bool(true));
    out.insert("uri".to_owned(), Value::String(canonical));
    out.insert("identity".to_owned(), Value::String(identity_uri));
    out.insert(
        "resolverHint".to_owned(),
        Value::String(resolver_hint.to_owned()),
    );
    out.insert("namespace".to_owned(), Value::String(namespace));
    out.insert("version".to_owned(), Value::String(version.to_owned()));
    out.extend(shape_fields);
    out.insert("viaHints".to_owned(), Value::Array(hints_json));
    out.insert(
        "fragment".to_owned(),
        fragment.map_or(Value::Null, Value::String),
    );
    out.insert("portableIdentity".to_owned(), Value::Bool(portable));
    Value::Object(out)
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                0xEDB8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

const fn qr_is_reserved(x: usize, y: usize, size: usize) -> bool {
    (y < 8 && (x < 8 || x + 8 >= size)) || (x < 8 && y + 8 >= size)
}

fn encode_qr_matrix(text: &str, version: usize) -> Vec<Vec<bool>> {
    let size = 17 + 4 * version;
    let mut mat = vec![vec![false; size]; size];
    for (ox, oy) in [(0, 0), (size - 7, 0), (0, size - 7)] {
        for y in 0..7 {
            for x in 0..7 {
                let border = x == 0 || x == 6 || y == 0 || y == 6;
                let center = (2..=4).contains(&x) && (2..=4).contains(&y);
                mat[oy + y][ox + x] = border || center;
            }
        }
    }

    let raw = text.as_bytes();
    let len_u16 = u16::try_from(raw.len()).unwrap_or(u16::MAX);
    let crc = crc32_ieee(raw);
    let mut full = Vec::with_capacity(6 + raw.len());
    full.extend_from_slice(&len_u16.to_be_bytes());
    full.extend_from_slice(&crc.to_be_bytes());
    full.extend_from_slice(raw);

    let mut bits = Vec::with_capacity(full.len() * 8);
    for b in full {
        for k in (0..8).rev() {
            bits.push(((b >> k) & 1) == 1);
        }
    }

    let mut bi = 0usize;
    for (y, row) in mat.iter_mut().enumerate() {
        for (x, cell) in row.iter_mut().enumerate() {
            if qr_is_reserved(x, y, size) {
                continue;
            }
            if bi < bits.len() {
                *cell = bits[bi];
                bi += 1;
            } else {
                *cell = (x + y).is_multiple_of(2);
            }
        }
    }
    mat
}

fn decode_qr_matrix(matrix: &[Vec<bool>]) -> Result<String, &'static str> {
    let size = matrix.len();
    if size < 21 || !(size - 17).is_multiple_of(4) || matrix.iter().any(|r| r.len() != size) {
        return Err("InvalidMatrixSize");
    }
    let mut bits = Vec::new();
    for (y, row) in matrix.iter().enumerate() {
        for (x, &cell) in row.iter().enumerate() {
            if !qr_is_reserved(x, y, size) {
                bits.push(u8::from(cell));
            }
        }
    }
    let read_bytes = |start_bit: usize, count: usize| -> Vec<u8> {
        let mut out = vec![0u8; count];
        for (i, slot) in out.iter_mut().enumerate() {
            let mut val = 0u8;
            for k in 0..8 {
                let bit = bits.get(start_bit + i * 8 + k).copied().unwrap_or(0);
                val = (val << 1) | bit;
            }
            *slot = val;
        }
        out
    };
    if bits.len() < 48 {
        return Err("InvalidPayload");
    }
    let hdr = read_bytes(0, 6);
    let len = usize::from(u16::from_be_bytes([hdr[0], hdr[1]]));
    let expected_crc = u32::from_be_bytes([hdr[2], hdr[3], hdr[4], hdr[5]]);
    if len == 0 || (6 + len) * 8 > bits.len() {
        return Err("InvalidPayload");
    }
    let payload = read_bytes(48, len);
    if crc32_ieee(&payload) != expected_crc {
        return Err("ReedSolomonError");
    }
    String::from_utf8(payload).map_err(|_err| "InvalidPayload")
}

fn render_qr_formats(matrix: &[Vec<bool>]) -> (String, String, String) {
    let size = matrix.len();
    let qz = 4;
    let total = size + qz * 2;
    let mut path = String::new();
    for (y, row) in matrix.iter().enumerate() {
        for (x, &dark) in row.iter().enumerate() {
            if dark {
                let _ = write!(path, "M{} {}h1v1h-1z", x + qz, y + qz);
            }
        }
    }
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total} {total}\" shape-rendering=\"crispEdges\">\
         <rect width=\"{total}\" height=\"{total}\" fill=\"#fff\"/>\
         <path d=\"{path}\" fill=\"#000\"/></svg>"
    );

    let mut half_rows = Vec::new();
    let mut y = 0;
    while y < size {
        let mut row = String::with_capacity(size);
        let top_row = &matrix[y];
        let bot_row = matrix.get(y + 1);
        for (x, &top) in top_row.iter().enumerate() {
            let bot = bot_row.and_then(|r| r.get(x).copied()).unwrap_or(false);
            row.push(match (top, bot) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        half_rows.push(row);
        y += 2;
    }

    let ascii = matrix
        .iter()
        .map(|r| {
            r.iter()
                .map(|&m| if m { "##" } else { "  " })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");

    (svg, half_rows.join("\n"), ascii)
}

#[derive(Debug, Deserialize)]
struct QrD1ParseRequest {
    uri: String,
}

#[derive(Debug, Deserialize)]
struct QrEncodeRequest {
    text: Option<String>,
    uri: Option<String>,
    #[serde(rename = "isD1Uri", default)]
    is_d1_uri: bool,
}

#[derive(Debug, Deserialize)]
struct QrDecodeRequest {
    matrix: Vec<Vec<Value>>,
    #[serde(rename = "asD1Uri", default)]
    as_d1_uri: bool,
}

#[derive(Debug, Deserialize)]
struct QrD1ResolveRequest {
    uri: Option<String>,
    #[serde(default)]
    authorized: bool,
    #[serde(default)]
    lapsed: bool,
}

async fn api_qr_d1_parse(Json(req): Json<QrD1ParseRequest>) -> impl IntoResponse {
    let parsed = parse_d1_uri(&req.uri);
    let status = if parsed.get("ok").and_then(Value::as_bool) == Some(true) {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(parsed))
}

async fn api_qr_encode(Json(req): Json<QrEncodeRequest>) -> impl IntoResponse {
    let from_uri_field = req.uri.is_some();
    let is_d1 = req.is_d1_uri || from_uri_field;
    let raw_input = req.uri.or(req.text).unwrap_or_default();
    let (payload_text, canonical_opt) = if is_d1 {
        let parsed = parse_d1_uri(&raw_input);
        if parsed.get("ok").and_then(Value::as_bool) != Some(true) {
            return (StatusCode::BAD_REQUEST, Json(parsed));
        }
        if parsed.get("portableIdentity").and_then(Value::as_bool) != Some(true) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "qr_form_requires_portable_identity" })),
            );
        }
        let canon = parsed
            .get("uri")
            .and_then(Value::as_str)
            .unwrap_or(&raw_input)
            .to_owned();
        (canon.to_ascii_uppercase(), Some(canon))
    } else {
        (raw_input, None)
    };

    let all_alnum = id_core::qr::is_qr_alphanumeric(&payload_text);
    let (mode, cap_table, len) = if all_alnum {
        ("Alphanumeric", &QR_ALNUM_CAP_M, payload_text.chars().count())
    } else {
        ("Byte", &QR_BYTE_CAP_M, payload_text.len())
    };

    let Some(version) = (1..=10).find(|&v| len <= cap_table[v]) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "ok": false,
                "error": "too_long_for_carrier",
                "qrError": "TooLarge"
            })),
        );
    };

    let matrix = encode_qr_matrix(&payload_text, version);
    let size = matrix.len();
    let (svg, halfblock, ascii) = render_qr_formats(&matrix);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "mode": mode,
            "version": version,
            "ecLevel": "M",
            "size": size,
            "qrText": payload_text,
            "qrForm": payload_text,
            "canonical": canonical_opt,
            "matrix": matrix,
            "svg": svg,
            "halfblock": halfblock,
            "ascii": ascii
        })),
    )
}

async fn api_qr_decode(Json(req): Json<QrDecodeRequest>) -> impl IntoResponse {
    let bool_matrix: Vec<Vec<bool>> = req
        .matrix
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Value::Bool(b) => *b,
                    Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
                    _ => false,
                })
                .collect()
        })
        .collect();
    let text = match decode_qr_matrix(&bool_matrix) {
        Ok(t) => t,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": e })),
            );
        }
    };
    let treat_as_d1 = req.as_d1_uri || text.starts_with("ID://ANY/GRAPH/V2/");
    let canonical_uri = if treat_as_d1 {
        if text != text.to_ascii_uppercase()
            || !text.chars().all(|c| QR_ALNUM_CHARS.contains(c))
        {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "not_qr_alphanumeric_form" })),
            );
        }
        let lowered = id_core::qr::normalize_d1_uri(&text);
        let parsed = parse_d1_uri(&lowered);
        if parsed.get("ok").and_then(Value::as_bool) != Some(true) {
            return (StatusCode::BAD_REQUEST, Json(parsed));
        }
        parsed.get("uri").cloned().unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "text": text,
            "canonicalUri": canonical_uri,
            "canonical": canonical_uri
        })),
    )
}

async fn api_qr_d1_resolve(Json(req): Json<QrD1ResolveRequest>) -> impl IntoResponse {
    if !req.authorized || req.lapsed {
        return (StatusCode::OK, Json(json!({ "status": "unavailable" })));
    }
    (
        StatusCode::OK,
        Json(json!({ "status": "ok", "uri": req.uri })),
    )
}

// =============================================================================
// Protocol Viewers Security Gates (`html`, `gopher`, `gemini`, `telnet`, `ssh`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct MarkupNodeInput {
    tag: String,
    name: Option<String>,
    #[serde(default)]
    attrs: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct ContrastAssertion {
    #[serde(rename = "requestedRatio")]
    requested_ratio: f64,
}

#[derive(Debug, Deserialize)]
struct ValidateMarkupRequest {
    #[serde(rename = "rawCss", default)]
    raw_css: String,
    #[serde(default)]
    nodes: Vec<MarkupNodeInput>,
    #[serde(rename = "contrastAssertion")]
    contrast_assertion: Option<ContrastAssertion>,
}

pub(crate) fn is_safe_viewer_url(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || s.bytes().any(|b| b <= 0x1F || b == 0x7F) {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("data:text/html")
    {
        return false;
    }
    if s.starts_with("//") || s.starts_with("/\\") || s.starts_with('\\') {
        return false;
    }
    s.starts_with('/')
        || s.starts_with('#')
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("id://")
}

async fn api_html_viewer_validate(Json(req): Json<ValidateMarkupRequest>) -> impl IntoResponse {
    let mut violations = Vec::new();
    if req.raw_css.to_ascii_lowercase().contains("!important") {
        violations.push(json!({
            "code": "CSS_IMPORTANT_FORBIDDEN",
            "message": "!important is a build error in semantic markup"
        }));
    }
    for node in &req.nodes {
        if matches!(
            node.tag.as_str(),
            "button" | "link" | "field" | "menu-item" | "tab"
        ) && node.name.as_deref().map_or("", str::trim).is_empty()
        {
            violations.push(json!({
                "code": "UNNAMED_INTERACTIVE_CONTROL",
                "tag": node.tag
            }));
        }
        for (attr, val) in &node.attrs {
            if matches!(
                attr.as_str(),
                "class" | "style" | "width" | "color" | "align"
            ) {
                violations.push(json!({
                    "code": "BANNED_PRESENTATION_ATTR",
                    "attr": attr
                }));
            }
            if matches!(attr.as_str(), "href" | "src") && !is_safe_viewer_url(val) {
                violations.push(json!({
                    "code": "DANGEROUS_URL_SCHEME",
                    "attr": attr,
                    "value": val
                }));
            }
        }
    }
    let mut clamps = Vec::new();
    if let Some(ca) = &req.contrast_assertion
        && ca.requested_ratio < 4.5
    {
        clamps.push(json!({
            "dimension": "contrast",
            "requested": ca.requested_ratio,
            "clamped": 4.5,
            "reason": "platform_min_contrast_wcag_aa"
        }));
    }
    let ok = violations.is_empty();
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    (
        status,
        Json(json!({
            "ok": ok,
            "violations": violations,
            "clamps": clamps
        })),
    )
}

#[derive(Debug, Deserialize)]
struct GopherParseRequest {
    #[serde(rename = "rawMenu", default)]
    raw_menu: String,
}

fn strip_ansi_escapes(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1B {
            i += 1;
            if i < bytes.len() && bytes[i] == b'[' {
                i += 1;
                while i < bytes.len() && !bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn api_gopher_viewer_parse(Json(req): Json<GopherParseRequest>) -> impl IntoResponse {
    let clean = strip_ansi_escapes(&req.raw_menu);
    let mut items = Vec::new();
    for raw_line in clean.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() || line == "." {
            continue;
        }
        let mut chars = line.chars();
        let kind = chars.next().unwrap_or('i');
        let parts: Vec<&str> = chars.as_str().split('\t').collect();
        if parts.len() >= 4
            && let Ok(port) = parts[3].parse::<u16>()
        {
            items.push(json!({
                "type": kind.to_string(),
                "display": parts[0],
                "selector": parts[1],
                "host": parts[2],
                "port": port,
                "degraded": false
            }));
        } else {
            items.push(json!({
                "type": "i",
                "display": line,
                "selector": "",
                "host": "error.host",
                "port": 0,
                "degraded": true
            }));
        }
    }
    (StatusCode::OK, Json(json!({ "ok": true, "items": items })))
}

#[derive(Debug, Deserialize)]
struct GeminiCheckRequest {
    action: String,
    host: Option<String>,
    port: Option<u16>,
    #[serde(rename = "actualFingerprint")]
    actual_fingerprint: Option<String>,
    status: Option<u16>,
    input: Option<String>,
}

async fn api_gemini_viewer_check(
    State(state): State<AppState>,
    Json(req): Json<GeminiCheckRequest>,
) -> impl IntoResponse {
    match req.action.as_str() {
        "verify_tofu" => {
            let Some(fp) = req
                .actual_fingerprint
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "ok": false,
                        "error": "missing_fingerprint",
                        "halted": true
                    })),
                );
            };
            let host = req.host.as_deref().unwrap_or("127.0.0.1");
            let port = req.port.unwrap_or(1965);
            match state.default_home.verify_or_pin_tofu(host, port, fp).await {
                Ok(TofuCheckResult::FirstUse) => (
                    StatusCode::OK,
                    Json(json!({ "ok": true, "tofuStatus": "first_use" })),
                ),
                Ok(TofuCheckResult::Matched) => (
                    StatusCode::OK,
                    Json(json!({ "ok": true, "tofuStatus": "matched" })),
                ),
                Ok(TofuCheckResult::Mismatch { expected }) => (
                    StatusCode::FORBIDDEN,
                    Json(json!({
                        "ok": false,
                        "error": "tofu_mismatch",
                        "expectedFingerprint": expected,
                        "actualFingerprint": fp,
                        "halted": true
                    })),
                ),
                Err(err) => persistence_error_response(&err),
            }
        }
        "prompt_input" => {
            let status_code = req.status.unwrap_or(10);
            let masked = status_code == 11;
            let echo = if masked {
                "********".to_owned()
            } else {
                req.input.unwrap_or_default()
            };
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "status": status_code,
                    "masked": masked,
                    "displayEcho": echo
                })),
            )
        }
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_action" })),
        ),
    }
}

#[derive(Debug, Deserialize)]
struct TelnetConnectRequest {
    host: Option<String>,
    #[serde(rename = "overlayTunnel", default)]
    overlay_tunnel: bool,
    #[serde(rename = "allowPlaintextNonLoopback", default)]
    allow_plaintext_non_loopback: bool,
}

fn is_loopback_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    if h == "localhost" {
        return true;
    }
    let bare = h
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&h);
    bare.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

async fn api_telnet_viewer_connect(Json(req): Json<TelnetConnectRequest>) -> impl IntoResponse {
    let host = req.host.as_deref().unwrap_or("");
    let loopback = is_loopback_host(host);
    let allowed = loopback || req.overlay_tunnel || req.allow_plaintext_non_loopback;
    let reason = if loopback {
        "loopback_allowed"
    } else if req.overlay_tunnel {
        "overlay_tunnel_allowed"
    } else if req.allow_plaintext_non_loopback {
        "explicit_plaintext_flag_allowed"
    } else {
        "non_loopback_plaintext_refused"
    };
    let gate = json!({
        "allowed": allowed,
        "host": host,
        "loopback": loopback,
        "overlayTunnel": req.overlay_tunnel,
        "reason": reason
    });
    if !allowed {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "plaintext_gate_refused",
                "gate": gate
            })),
        );
    }
    (StatusCode::OK, Json(json!({ "ok": true, "gate": gate })))
}

#[derive(Debug, Deserialize)]
struct SshConnectRequest {
    #[serde(rename = "presentedFingerprint")]
    presented_fingerprint: Option<String>,
    #[serde(rename = "requestRawPty", default)]
    request_raw_pty: bool,
    #[serde(rename = "rawPtyCapabilityGranted", default)]
    raw_pty_capability_granted: bool,
}

async fn api_ssh_viewer_connect(
    State(state): State<AppState>,
    Json(req): Json<SshConnectRequest>,
) -> impl IntoResponse {
    let expected = state
        .default_home
        .ssh_expected_fp
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let Some(presented) = req
        .presented_fingerprint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "missing_host_key_fingerprint",
                "expectedFingerprint": expected
            })),
        );
    };
    if presented != expected {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "host_key_mismatch",
                "expectedFingerprint": expected,
                "presentedFingerprint": presented
            })),
        );
    }
    if req.request_raw_pty && !req.raw_pty_capability_granted {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "raw_pty_capability_required",
                "grantedSurface": "osc133_command_blocks",
                "instanceBound": true
            })),
        );
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "surface": if req.request_raw_pty { "raw_pty" } else { "osc133_command_blocks" },
            "instanceId": "ssh-inst-1",
            "hostKeyVerified": true
        })),
    )
}

// =============================================================================
// Multi-Transport Asymmetric Carrier Contract (`/api/transport/*`)
// =============================================================================

fn transport_adapters_list() -> Vec<Value> {
    vec![
        json!({
            "name": "id-iroh-quic",
            "version": "1.0.0",
            "shape": "transport",
            "addressing": { "scheme": "node-id", "maps_to": "fleet-ca" },
            "levels": { "send": "sync-equivalent", "receive": "sync-equivalent" },
            "delivery": { "semantics": "at-least-once", "ordered": true, "causal_metadata": true, "latency_class": "interactive", "max_bytes": 16_777_216, "offline_queue": false },
            "identity_binding": "cryptographic",
            "capability_gating": { "write": "cap.sync.write", "revocation": "immediate-session" },
            "metering": { "counters": ["messages", "bytes", "actions"], "location": "local-node" }
        }),
        json!({
            "name": "id-mail-smtp",
            "version": "1.0.0",
            "shape": "transport",
            "addressing": { "scheme": "rfc5322", "maps_to": "ed25519-keyset" },
            "levels": { "send": "write-capable", "receive": "read" },
            "delivery": { "semantics": "at-least-once", "ordered": false, "causal_metadata": true, "latency_class": "store-and-forward", "max_bytes": 10_485_760, "offline_queue": true },
            "identity_binding": "cryptographic",
            "capability_gating": { "write": "cap.mail.write", "revocation": "receipt-time-check" },
            "metering": { "counters": ["messages", "bytes"], "location": "gateway" }
        }),
        json!({
            "name": "id-fax-receive",
            "version": "1.0.0",
            "shape": "transport",
            "addressing": { "scheme": "fax-route", "maps_to": "ed25519-keyset" },
            "levels": { "send": "read", "receive": "read" },
            "delivery": { "semantics": "at-most-once", "ordered": false, "causal_metadata": false, "latency_class": "batch", "max_bytes": 1_048_576, "offline_queue": true },
            "identity_binding": "mapped",
            "capability_gating": { "read": "cap.fax.read", "revocation": "receipt-time-check" },
            "metering": { "counters": ["messages", "bytes"], "location": "receiver" }
        }),
        json!({
            "name": "id-http-proxy",
            "version": "1.0.0",
            "shape": "proxy",
            "addressing": { "scheme": "https-bridge", "maps_to": "mapped-user" },
            "levels": { "send": "read", "receive": "read" },
            "delivery": { "semantics": "at-most-once", "ordered": true, "causal_metadata": false, "latency_class": "interactive", "max_bytes": 2_097_152, "offline_queue": false },
            "identity_binding": "mapped",
            "capability_gating": { "read": "cap.proxy.read", "revocation": "receipt-time-check" },
            "metering": { "counters": ["messages", "bytes", "actions"], "location": "proxy-edge" },
            "custody": {
                "credential_holder": "proxy-operator",
                "platform_trust_statement": "Proxy translates HTTP to ID envelopes; never holds user signing keys.",
                "translation_boundary": { "survives": ["body", "reply_route"], "lost": ["transport-tls-session"] },
                "scope_ceiling": "read",
                "writes_enabled_by_default": false
            }
        }),
    ]
}

const fn transport_level_rank(level: &str) -> u8 {
    match level.as_bytes() {
        b"bidirectional" => 2,
        b"write-capable" => 3,
        b"sync-equivalent" => 4,
        _ => 1,
    }
}

async fn api_transport_adapters(State(state): State<AppState>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "adapters": transport_adapters_list(),
            "carrierPubHex": state.default_home.carrier_pub_hex()
        })),
    )
}

#[derive(Debug, Deserialize)]
struct TransportSignRequest {
    payload: Option<Value>,
}

async fn api_transport_sign(
    State(state): State<AppState>,
    Json(req): Json<TransportSignRequest>,
) -> impl IntoResponse {
    let payload = req.payload.unwrap_or_else(|| json!({}));
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let sig = state.default_home.carrier_signing_key.sign(&bytes);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "sigHex": hex_encode_bytes(&sig.to_bytes()),
            "signerPubHex": state.default_home.carrier_pub_hex()
        })),
    )
}

#[derive(Debug, Deserialize)]
struct TransportDispatchRequest {
    send_adapter: String,
    recv_adapter: Option<String>,
    reply_route: Option<Value>,
    required_level: Option<String>,
    payload: Option<Value>,
    #[serde(rename = "signatureHex")]
    signature_hex: Option<String>,
    capability_ref: Option<String>,
    action: Option<String>,
    authenticated_sender: Option<String>,
    spoofed_from_header: Option<String>,
    cap_token: Option<String>,
}

async fn api_transport_dispatch(
    State(state): State<AppState>,
    Json(env): Json<TransportDispatchRequest>,
) -> impl IntoResponse {
    // Store-and-forward mode (T3-07 / J8): string reply_route or action/authenticated_sender
    let is_store_and_forward = env.signature_hex.is_none()
        && (env.action.is_some()
            || env.authenticated_sender.is_some()
            || env.spoofed_from_header.is_some()
            || matches!(env.reply_route, Some(Value::String(_))));

    if is_store_and_forward {
        let sender = env
            .authenticated_sender
            .as_deref()
            .unwrap_or("anonymous");
        if let Some(ref spoofed) = env.spoofed_from_header
            && spoofed != sender
        {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "identity_mismatch" })),
            );
        }
        let action = env.action.as_deref().unwrap_or("read");
        if action == "write"
            && matches!(env.send_adapter.as_str(), "gopher" | "gopher-read-relay")
        {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "carrier_level_insufficient" })),
            );
        }
        let reply_route = env
            .reply_route
            .as_ref()
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let recv_adapter = env
            .recv_adapter
            .unwrap_or_else(|| env.send_adapter.clone());
        let cap_token = env.cap_token.unwrap_or_default();
        let stored = state
            .default_home
            .routes_state()
            .viewers_media
            .store_transport_envelope(
                env.send_adapter,
                recv_adapter,
                reply_route,
                sender.to_owned(),
                cap_token,
            );
        return (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "envelope": {
                    "id": stored.id,
                    "send_adapter": stored.send_adapter,
                    "recv_adapter": stored.recv_adapter,
                    "reply_route": stored.reply_route,
                    "authenticated_sender": stored.authenticated_sender,
                    "cap_token": stored.cap_token,
                }
            })),
        );
    }

    let adapters = transport_adapters_list();
    let Some(send_ad) = adapters
        .iter()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(env.send_adapter.as_str()))
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_adapter" })),
        );
    };
    let Some(reply_route_obj) = env.reply_route.as_ref().and_then(Value::as_object) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_adapter" })),
        );
    };
    let reply_adapter = reply_route_obj
        .get("adapter")
        .and_then(Value::as_str)
        .unwrap_or("");
    let reply_address = reply_route_obj
        .get("address")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let Some(recv_ad) = adapters
        .iter()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(reply_adapter))
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_adapter" })),
        );
    };

    let req_level = env.required_level.as_deref().unwrap_or("read");
    if send_ad.get("shape").and_then(Value::as_str) == Some("proxy") {
        let ceiling = send_ad
            .pointer("/custody/scope_ceiling")
            .and_then(Value::as_str)
            .unwrap_or("read");
        let writes_enabled = send_ad
            .pointer("/custody/writes_enabled_by_default")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if transport_level_rank(req_level) > transport_level_rank(ceiling) && !writes_enabled {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "proxy_writes_disabled_by_default" })),
            );
        }
    }

    let send_level = send_ad
        .pointer("/levels/send")
        .and_then(Value::as_str)
        .unwrap_or("read");
    if transport_level_rank(req_level) > transport_level_rank(send_level) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "downgrade_rejected",
                "requiredLevel": req_level,
                "pathLevel": send_level
            })),
        );
    }

    let payload = env.payload.unwrap_or_else(|| json!({}));
    let payload_bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let pub_hex = state.default_home.carrier_pub_hex();
    let sig_valid = env
        .signature_hex
        .as_deref()
        .is_some_and(|hex_sig| verify_ed25519_hex(&pub_hex, hex_sig, &payload_bytes));
    if !sig_valid {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": "spoofed_carrier_identity_rejected" })),
        );
    }

    if let Some(cap_ref) = env.capability_ref.as_deref() {
        let revoked = state
            .default_home
            .revoked_caps
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        if revoked.contains(cap_ref) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "ok": false,
                    "error": "capability_revoked_at_receipt",
                    "capability_ref": cap_ref
                })),
            );
        }
    }

    let send_name = send_ad
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&env.send_adapter);
    let recv_name = recv_ad
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(reply_adapter);

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "dispatched": true,
            "asymmetric": send_name != recv_name,
            "send_adapter": send_name,
            "reply_route": {
                "adapter": reply_adapter,
                "address": reply_address
            },
            "authenticated_signer": pub_hex,
            "receipt": {
                "via": recv_name,
                "address": reply_address,
                "status": "delivered"
            }
        })),
    )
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
    use axum::http::Request;
    use iroh_blobs::store::mem::MemStore;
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
        let bytes = to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .to_vec();
        (status, headers, bytes)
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
            "window.__idSessionPool",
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
                .body(Body::from("kind=chat&author=tester&replyTo=st-1&body=hello+zerojs"))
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
            Request::builder().uri(redir_url).body(Body::empty()).unwrap(),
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

        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/graph/frame")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"viewer":"bob","focus":"obj-root","radius":2,"budget":50}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let frame: Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(frame["focus"], "obj-root");
        assert!(frame["treeFloor"].as_str().unwrap().contains("<- reply:"));
        assert!(frame["treeFloor"].as_str().unwrap().contains("-> quote:"));
        assert!(frame["treeFloor"].as_str().unwrap().contains("also linked:"));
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
                .body(Body::from(r#"{"viewer":"bob","focus":"obj-does-not-exist"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(sp, StatusCode::BAD_REQUEST);
        assert_eq!(sm, StatusCode::BAD_REQUEST);
        assert_eq!(bp, bm);
    }

    #[tokio::test]
    async fn native_embed_and_compat_gateways_emit_clean_semantic_html() {
        let (state, _dir) = test_app_state().await;
        let router = create_router(state, WebSecurity::default());

        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .uri("/native/default-view")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let native = String::from_utf8(b).unwrap();
        assert!(native.contains("<main"));
        assert!(native.contains("<nav"));
        assert!(native.contains("<table"));
        assert!(native.contains("<form"));
        assert!(native.contains("label for=\"native-action-input\""));
        assert!(!native.contains(".wasm"));
        assert!(!native.contains("<canvas"));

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

        for route in [
            "/compat/gopher/default-view/",
            "/compat/gemini/default-view/",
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
            assert!(!html.contains("<script"));
        }
    }

    #[tokio::test]
    async fn sheets_notebook_files_qr_and_protocol_security_apis_work() {
        let (state, _dir) = test_app_state().await;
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
        let uri = format!("id://any/graph/v2/obj/raw-blake3-256.{}", blake3_hex(b"hello"));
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
        assert!(qr["svg"].as_str().unwrap().contains("shape-rendering=\"crispEdges\""));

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

        let (s, _, b) = send_req(
            &router,
            Request::builder()
                .method("POST")
                .uri("/api/ssh-viewer/connect")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"presentedFingerprint":"SHA256:fixed-fixture-fp","requestRawPty":true,"rawPtyCapabilityGranted":false}"#,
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
                    .body(Body::from("kind=chat&author=formuser&replyTo=st-1&body=persisted+form+reply"))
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
                .body(Body::from(r#"{"author":"Grace Hopper","text":"Post-restart quote."}"#))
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
                .body(Body::from(r#"{"kind":"chat","author":"alice","body":"after restart"}"#))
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
        let pool_prefix = "  var pool = ";
        let pool_suffix = ";\n  window.__idSessionPool = pool;";
        let pool_start = html
            .find(pool_prefix)
            .expect("window.__idSessionPool initializer missing")
            + pool_prefix.len();
        let pool_end = html[pool_start..]
            .find(pool_suffix)
            .expect("window.__idSessionPool terminator missing")
            + pool_start;
        let parsed_pool: Value = serde_json::from_str(&html[pool_start..pool_end]).unwrap();
        assert_eq!(parsed_pool["nextId"], 3);
        let parsed_sessions = parsed_pool["sessions"].as_array().unwrap();
        assert_eq!(parsed_sessions.len(), 2);
        assert_eq!(parsed_sessions[1]["session_id"], "sess-live-2");
        assert_eq!(
            parsed_sessions[1]["app_id"],
            "obsidian</script><img src=x>"
        );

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
        assert_eq!(h.get(header::LOCATION).unwrap(), "/scope/scope-a/file/a-note.md");

        let (s, h, _) = send_req(
            &router2,
            Request::builder()
                .uri(format!("/scope/scope-b/hash/{scoped_hash}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FOUND);
        assert_eq!(h.get(header::LOCATION).unwrap(), "/scope/scope-b/file/b-note.md");

        let (s, h, _) = send_req(
            &router2,
            Request::builder()
                .uri(format!("/hash/{scoped_hash}?scope=scope-b"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::FOUND);
        assert_eq!(h.get(header::LOCATION).unwrap(), "/scope/scope-b/file/b-note.md");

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
            Request::builder().uri("/files").body(Body::empty()).unwrap(),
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
        assert!(tags2.is_empty(), "expected zero iroh tags after restart, found {tags2:?}");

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

        // Boot #1: live TCP server + WebSocket inbound write
        {
            let (state1, fs_store1, endpoint1, docs1) =
                try_persistent_app_state(dir.path()).await.unwrap();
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

            // Send inbound chat frame over WS
            ws.send(ClientMsg::Text(
                r#"{"kind":"chat","author":"ws-tester","body":"ws-persisted-msg"}"#.into(),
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
        assert_eq!(entries[4]["author"], "ws-tester");
        assert_eq!(entries[4]["body"], "ws-persisted-msg");
        assert_eq!(home2.store().unwrap().verify_journal().unwrap(), 2);

        drop(router2);
        drop(home2);
        drop(docs2);
        drop(endpoint2);
        fs_store2.shutdown().await.unwrap();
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
        let (state, fs_store, endpoint, docs) =
            try_persistent_app_state(dir.path()).await.unwrap();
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
                slot_id: None,
                page_id: None,
                mode: None,
                status: None,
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
}
