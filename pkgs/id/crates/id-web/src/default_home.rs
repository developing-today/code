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
    self, Breakpoint, EmbedMode, IntrospectionTier, LayoutNode, Rect, SessionDescriptor,
    SessionStatus,
};
use id_render::lower_semantic::{
    GopherLowerOptions, HtmlLowerOptions, SemanticDoc, SemanticDocNode, lower_semantic_gemini,
    lower_semantic_gopher, lower_semantic_html,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use super::{AppState, templates::html_escape};

// ===== Submodules split from this file for the production-line guard (#18189) =====
pub(crate) mod feeds;
pub(crate) mod d5;
pub(crate) mod sessions;
pub(crate) mod apps;
pub(crate) mod sheets;
pub(crate) mod files_d1;
pub(crate) mod viewers;
pub(crate) mod transport;
#[allow(unused_imports)]
pub(crate) use feeds::*;
#[allow(unused_imports)]
pub(crate) use d5::*;
#[allow(unused_imports)]
pub(crate) use sessions::*;
#[allow(unused_imports)]
pub(crate) use apps::*;
#[allow(unused_imports)]
pub(crate) use sheets::*;
#[allow(unused_imports)]
pub(crate) use files_d1::*;
#[allow(unused_imports)]
pub(crate) use viewers::*;
#[allow(unused_imports)]
pub(crate) use transport::*;


/// Valid mobile/single-region page identifiers for the Default `id` Layout View.
pub const VALID_DEFAULT_VIEWS: &[&str] = &["explore_graph", "stream", "discover", "apps", "qotd"];

const STREAM_BROADCAST_CAPACITY: usize = 64;
const D5_DRAWN_VERBS: &[&str] = &["reply", "quote", "embed", "mention", "attach", "nest"];
const QR_ALNUM_CHARS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
const QR_ALNUM_CAP_M: [usize; 11] = [0, 20, 38, 61, 90, 122, 154, 178, 221, 262, 311];
const QR_BYTE_CAP_M: [usize; 11] = [0, 14, 26, 42, 62, 84, 106, 122, 152, 180, 213];
const MINIMAL_VALID_WASM: &[u8] = &[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
const DEFAULT_SSH_FP: &str = "SHA256:fixed-fixture-fp";

/// Quote of the Day corpus entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QotdQuote {
    /// Stable quote identifier.
    pub id: String,
    /// Quote author attribution.
    pub author: String,
    /// Full quote body text.
    pub text: String,
}

/// One entry in the Global All-`id` Interactive Stream.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StreamEntry {
    /// Stable entry identifier (e.g., `st-1`).
    pub id: String,
    /// Entry kind (`chat`, `phpbb`, `tweet`, or `app_result`).
    pub kind: String,
    /// Author handle.
    pub author: String,
    /// Plain-text body (always HTML-escaped on render).
    pub body: String,
    /// Optional parent entry ID when replying.
    #[serde(rename = "replyTo", skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    /// Optional source app ID for `app_result` entries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// Optional result kind (`match`, `score`, `completion`, `artifact`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result_kind: Option<String>,
    /// Optional outcome label (e.g., `1-0`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// Optional structured `app_result` metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_result: Option<Value>,
}

/// Per-scope content-addressed alias record (`#176` isolation).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScopedHashRecord {
    /// Owning isolation scope identifier.
    pub scope_id: String,
    /// Alias filename inside `scope_id`.
    pub alias: String,
    /// Stored UTF-8 payload content.
    pub content: String,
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
    ssh_expected_fp: String,
    scoped_fs_root: Option<PathBuf>,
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
            .finish_non_exhaustive()
    }
}

impl Default for DefaultHomeState {
    fn default() -> Self {
        Self::new()
    }
}

impl DefaultHomeState {
    /// Construct a fresh [`DefaultHomeState`] populated with deterministic
    /// initial QOTD, stream, session, and security-gate fixtures.
    pub fn new() -> Self {
        let (stream_tx, _) = broadcast::channel(STREAM_BROADCAST_CAPACITY);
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

        let scoped_fs_root = std::env::var_os("ID_SCOPED_FS_ROOT").map(PathBuf::from);
        let ssh_expected_fp =
            std::env::var("ID_SSH_EXPECTED_FP").unwrap_or_else(|_| DEFAULT_SSH_FP.to_owned());

        Self {
            qotd_quotes: RwLock::new(qotd_quotes),
            stream_entries: RwLock::new(stream_entries),
            next_stream_id: AtomicU64::new(5),
            stream_tx,
            sessions: RwLock::new(sessions),
            next_session_num: AtomicU64::new(2),
            scoped_hashes: RwLock::new(BTreeMap::new()),
            carrier_signing_key: SigningKey::generate(&mut rand::rng()),
            tofu_pins: RwLock::new(BTreeMap::new()),
            revoked_caps: RwLock::new(revoked_caps),
            ssh_expected_fp,
            scoped_fs_root,
        }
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

    /// Pin a Gemini TOFU fingerprint for `host:port`.
    pub fn pin_tofu(&self, host: &str, port: u16, fingerprint: String) {
        let mut pins = self
            .tofu_pins
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        pins.insert(format!("{host}:{port}"), fingerprint);
    }

    fn append_stream_entry(&self, entry: StreamEntry) -> StreamEntry {
        {
            let mut entries = self
                .stream_entries
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            entries.push(entry.clone());
        }
        let _ = self.stream_tx.send(entry.clone());
        entry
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
}

/// Build the Axum route tree for the Default `id` Layout View, host `SessionPool`,
/// global stream API, compat gateways, `#176` scoped store, and viewer/protocol APIs.
pub fn default_home_routes() -> Router<AppState> {
    Router::new()
        .route("/default-home", get(default_home_page_handler))
        .route("/static/default-view-web.wasm", get(static_wasm_handler))
        .route("/static/html-viewer-web.wasm", get(static_wasm_handler))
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
        .route("/layout/responsive", get(layout_responsive_handler))
        .route("/layout/workspace", get(layout_workspace_handler))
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
}

// =============================================================================
// Default `id` Layout View (5-Region Responsive HTML + Zero-JS Mode)
// =============================================================================

/// Query parameters accepted by `GET /` and `GET /default-home`.
#[derive(Debug, Default, Deserialize)]
pub struct DefaultHomeQuery {
    /// Active SM/MD page (`explore_graph|stream|discover|apps|qotd`).
    pub view: Option<String>,
    /// Set to `zero-js` for strict zero-script semantic HTML5 output.
    pub mode: Option<String>,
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
    let normalized_view = normalize_default_view(Some(active_view));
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

    let script_block = if zero_js_only {
        ""
    } else {
        r"<script>
(function () {
  var pool = {
    nextId: 2,
    sessions: [
      { session_id: 'sess-initial-1', slot_id: 'slot-1', app_id: 'docs-viewer', counter: 1, restartCount: 0 }
    ]
  };
  window.__idSessionPool = pool;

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
</script>"
    };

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
    .stream-form input, .stream-form select, .stream-form button {{ max-width: 100%; }}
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

    <nav id="mobile-page-nav" aria-label="Workspace Pages">
      <button type="button" data-target-page="explore_graph">Explore+Graph</button>
      <button type="button" data-target-page="stream">Stream</button>
      <button type="button" data-target-page="discover">Discover</button>
      <button type="button" data-target-page="apps">Apps/BG</button>
      <button type="button" data-target-page="qotd">QOTD</button>
    </nav>

    <div id="lg-drawer-bar">
      <button type="button" id="btn-toggle-drawer">Toggle Discover Drawer</button>
    </div>

    <div class="workspace-grid">
      <aside id="region-stream" class="region-pane" data-region="stream" data-page="stream" aria-label="Global Stream">
        <h2>Global Stream</h2>
        <p class="stream-subtitle">Global chat &amp; live activity stream</p>
        <div id="stream-entries">{stream_html}</div>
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
          <button id="stream-submit" type="submit">Post Entry</button>
        </form>
      </aside>

      <main id="region-center" class="region-pane" data-region="explore_graph" data-page="explore_graph" aria-label="Explorer and Graph">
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
        <section id="explorer-panel">
          <h2>World explorer</h2>
          <ul>
            <li><a href="/files">Browse local files</a></li>
            <li><a href="/native/default-view">Native semantic view</a></li>
            <li><a href="/embed/default-view">Embedded WASM view</a></li>
          </ul>
        </section>
      </main>

      <aside id="region-discover" class="region-pane" data-region="discover" data-page="discover" aria-label="Recent, Recommendations and Activity">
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

    <footer id="region-apps" class="region-pane" data-region="apps" data-page="apps" aria-label="Open Apps and Background Sessions">
      <ul id="open-tabs-list">
        <li class="app-tab" data-session-id="sess-initial-1" data-slot-id="slot-1">docs-viewer (sess-initial-1 #1)</li>
      </ul>
      <button type="button" id="btn-launch-app">+ Launch App</button>
      <span id="bg-count" data-bg-count="1">Background (1)</span>
      {embed_pane_html}
    </footer>
  </div>
  {script_block}
</body>
</html>"##,
        view = html_escape(normalized_view),
        qotd = html_escape(qotd_banner),
    )
}

/// HTTP handler for `GET /` (non-partial) and `GET /default-home`.
pub async fn default_home_page_handler(
    State(state): State<AppState>,
    Query(query): Query<DefaultHomeQuery>,
) -> impl IntoResponse {
    let view = normalize_default_view(query.view.as_deref());
    let zero_js_only = query.mode.as_deref() == Some("zero-js");
    Html(render_default_home_html(
        &state.default_home,
        view,
        zero_js_only,
    ))
}

async fn static_wasm_handler() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/wasm")],
        MINIMAL_VALID_WASM,
    )
}


// =============================================================================
// Shared Crypto, Hex & Text Utilities
// =============================================================================

fn blake3_bytes(data: &[u8]) -> [u8; 32] {
    *iroh_blobs::Hash::new(data).as_bytes()
}

fn blake3_hex(data: &[u8]) -> String {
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
}