//! Responsive & Workspace layout HTML pages, Tier 0–3 layout introspection,
//! workspace session pool API, real `id-caps` purity/composition/notice/two-key/
//! classify/library-gate APIs, and `#17070` offline draft sync.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{PoisonError, RwLock};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use id_caps::cap_class::{CLASS_UNKNOWN, resolve_cap_class};
use id_caps::cap_diff::{self, compare};
use id_caps::cap_notice::{honesty_line_for_policy, notice_for_diff};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, check_cross_boundary_call, evaluate,
};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, HttpFetchSource, ImpurityKind, PROVIDER_REGISTRY, ProviderSide,
    PurityClass, is_sensor_cap,
};
use id_core::layout::{
    self, CAP_LAYOUT_SELF, IntrospectionTier, LayoutNode, Rect, ResolvedSlot, tier_allowed,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;

use super::apps_common::{html_nosniff, json_nosniff};

const MAX_API_LAYOUT_DEPTH: usize = 16;

#[derive(Debug, Clone)]
struct WorkspaceBgSession {
    session_id: String,
    app_id: String,
    state: String,
    ticks: u64,
    last_activity_ms: u64,
    unread_count: u64,
    granted_cap_classes: Vec<String>,
    escalated: bool,
}

impl WorkspaceBgSession {
    fn to_json(&self) -> Value {
        json!({
            "session_id": self.session_id,
            "app_id": self.app_id,
            "state": self.state,
            "ticks": self.ticks,
            "last_activity_ms": self.last_activity_ms,
            "unread_count": self.unread_count,
            "granted_cap_classes": self.granted_cap_classes,
            "escalated": self.escalated,
        })
    }
}

/// Per-`AppState` mutable state for workspace background sessions, synced drafts,
/// and cross-app stream D3 reply backlinks.
#[derive(Debug)]
pub(crate) struct LayoutCapsState {
    workspace_bg_sessions: RwLock<Vec<WorkspaceBgSession>>,
    synced_drafts: RwLock<BTreeMap<String, String>>,
    stream_replies: RwLock<BTreeMap<String, Vec<Value>>>,
}

impl Default for LayoutCapsState {
    fn default() -> Self {
        let sessions = vec![
            WorkspaceBgSession {
                session_id: "sess-game-1".to_owned(),
                app_id: "chess".to_owned(),
                state: "background".to_owned(),
                ticks: 1,
                last_activity_ms: 1000,
                unread_count: 1,
                granted_cap_classes: vec!["cap.none".to_owned()],
                escalated: false,
            },
            WorkspaceBgSession {
                session_id: "sess-net-2".to_owned(),
                app_id: "irc".to_owned(),
                state: "background".to_owned(),
                ticks: 1,
                last_activity_ms: 1050,
                unread_count: 2,
                granted_cap_classes: vec!["chat.read".to_owned(), "chat.write".to_owned()],
                escalated: true,
            },
        ];
        Self {
            workspace_bg_sessions: RwLock::new(sessions),
            synced_drafts: RwLock::new(BTreeMap::new()),
            stream_replies: RwLock::new(BTreeMap::new()),
        }
    }
}

impl LayoutCapsState {
    /// Append a D3 cross-app reply backlink targeting `target_id` without mutating
    /// the original stream item's content digest.
    pub(crate) fn push_stream_reply(&self, target_id: &str, reply: Value) {
        self.stream_replies
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(target_id.to_owned())
            .or_default()
            .push(reply);
    }

    /// Snapshot cross-app replies targeting `target_id`.
    pub(crate) fn replies_for_stream_item(&self, target_id: &str) -> Vec<Value> {
        self.stream_replies
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(target_id)
            .cloned()
            .unwrap_or_default()
    }
}

/// Build the layout HTML/API, capabilities API, and drafts sync router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        // Dedicated responsive & workspace HTML pages
        .route("/layout/responsive", get(layout_responsive_page))
        .route("/layout/workspace", get(layout_workspace_page))
        // Layout introspection & workspace API
        .route("/api/layout/introspect", post(api_layout_introspect))
        .route("/api/layout/workspace", post(api_layout_workspace))
        // Capabilities & Permissions APIs (backed by real `id-caps`)
        .route("/api/caps/compose", post(api_caps_compose))
        .route(
            "/api/caps/cross-boundary-call",
            post(api_caps_cross_boundary_call),
        )
        .route("/api/caps/notice", post(api_caps_notice))
        .route("/api/caps/client-catalog", get(api_caps_client_catalog))
        .route("/api/caps/two-key-check", post(api_caps_two_key_check))
        .route("/api/caps/classify", post(api_caps_classify))
        .route("/api/caps/library-gate", post(api_caps_library_gate))
        // #17070 Offline Draft Sync
        .route(
            "/api/drafts/sync",
            get(api_drafts_sync_get).post(api_drafts_sync_post),
        )
}

// =============================================================================
// Shared Layout Tree Normalization & Depth Cap (Depth <= 16)
// =============================================================================

/// Normalize a `PascalCase` or `snake_case` recursive layout tree JSON value while
/// enforcing maximum nesting depth `<= 16`.
pub(crate) fn normalize_layout_tree(val: &Value, depth: usize) -> Result<Value, &'static str> {
    if depth > MAX_API_LAYOUT_DEPTH {
        return Err("depth_limit_exceeded");
    }
    let Some(obj) = val.as_object() else {
        return Err("invalid_layout_json");
    };
    let mut out = obj.clone();
    let kind_raw = out.get("kind").and_then(Value::as_str).unwrap_or("");
    let kind_norm = match kind_raw {
        "Leaf" | "leaf" => "leaf",
        "Split" | "split" => "split",
        "Grid" | "grid" => "grid",
        "SidePanel" | "side_panel" => "side_panel",
        "Tabs" | "tabs" => "tabs",
        _ => return Err("invalid_layout_json"),
    };
    out.insert("kind".to_owned(), Value::String(kind_norm.to_owned()));

    match kind_norm {
        "leaf" => {
            if !out.contains_key("slot_id") {
                out.insert("slot_id".to_owned(), Value::String("slot".to_owned()));
            }
            if !out.contains_key("app_id") {
                out.insert("app_id".to_owned(), Value::String("app".to_owned()));
            }
        }
        "split" => {
            let children = out
                .get("children")
                .and_then(Value::as_array)
                .ok_or("invalid_layout_json")?;
            let mut norm_children = Vec::with_capacity(children.len());
            for child in children {
                norm_children.push(normalize_layout_tree(child, depth + 1)?);
            }
            out.insert("children".to_owned(), Value::Array(norm_children));
        }
        "grid" => {
            let cells = out
                .get("cells")
                .and_then(Value::as_array)
                .ok_or("invalid_layout_json")?;
            let mut norm_cells = Vec::with_capacity(cells.len());
            for cell in cells {
                norm_cells.push(normalize_layout_tree(cell, depth + 1)?);
            }
            out.insert("cells".to_owned(), Value::Array(norm_cells));
        }
        "side_panel" => {
            let center = out.get("center").ok_or("invalid_layout_json")?;
            let norm_center = normalize_layout_tree(center, depth + 1)?;
            out.insert("center".to_owned(), norm_center);

            let sides = out
                .get("sides")
                .and_then(Value::as_array)
                .ok_or("invalid_layout_json")?;
            let mut norm_sides = Vec::with_capacity(sides.len());
            for side in sides {
                let mut side_obj = side.as_object().cloned().ok_or("invalid_layout_json")?;
                let side_node = side_obj.get("node").ok_or("invalid_layout_json")?;
                let norm_node = normalize_layout_tree(side_node, depth + 1)?;
                side_obj.insert("node".to_owned(), norm_node);
                side_obj
                    .entry("weight".to_owned())
                    .or_insert_with(|| json!(20));
                side_obj
                    .entry("collapsible".to_owned())
                    .or_insert_with(|| json!(false));
                norm_sides.push(Value::Object(side_obj));
            }
            out.insert("sides".to_owned(), Value::Array(norm_sides));
        }
        "tabs" => {
            out.entry("bar_pos".to_owned())
                .or_insert_with(|| Value::String("top".to_owned()));
            out.entry("active_idx".to_owned())
                .or_insert_with(|| json!(0));
            let tabs = out
                .get("tabs")
                .and_then(Value::as_array)
                .ok_or("invalid_layout_json")?;
            let mut norm_tabs = Vec::with_capacity(tabs.len());
            for tab in tabs {
                let mut tab_obj = tab.as_object().cloned().ok_or("invalid_layout_json")?;
                let tab_node = tab_obj.get("node").ok_or("invalid_layout_json")?;
                let norm_node = normalize_layout_tree(tab_node, depth + 1)?;
                tab_obj.insert("node".to_owned(), norm_node);
                tab_obj
                    .entry("id".to_owned())
                    .or_insert_with(|| Value::String("tab".to_owned()));
                tab_obj
                    .entry("label".to_owned())
                    .or_insert_with(|| Value::String("Tab".to_owned()));
                tab_obj
                    .entry("badge".to_owned())
                    .or_insert_with(|| Value::String(String::new()));
                norm_tabs.push(Value::Object(tab_obj));
            }
            out.insert("tabs".to_owned(), Value::Array(norm_tabs));
        }
        _ => return Err("invalid_layout_json"),
    }
    Ok(Value::Object(out))
}

/// Convert active solved slots into the `{ slot_id, app_id, x, y, w, h }` rects shape.
pub(crate) fn slots_to_rects_json(slots: &[ResolvedSlot]) -> Vec<Value> {
    slots
        .iter()
        .filter(|s| s.active)
        .map(|s| {
            json!({
                "slot_id": s.slot_id,
                "app_id": s.app_id,
                "x": s.rect.x,
                "y": s.rect.y,
                "w": s.rect.width,
                "h": s.rect.height,
            })
        })
        .collect()
}

/// Decode a preset name or raw tree JSON value into a [`LayoutNode`], checking
/// depth `<= 16`.
pub(crate) fn resolve_layout_node(
    raw_tree: Option<&Value>,
    preset_name: Option<&str>,
) -> Result<(LayoutNode, String), String> {
    if let Some(raw) = raw_tree {
        let normalized = normalize_layout_tree(raw, 0).map_err(str::to_owned)?;
        let encoded =
            serde_json::to_string(&normalized).map_err(|_err| "invalid_layout_json".to_owned())?;
        let node = layout::decode(&encoded).map_err(|err| err.to_string())?;
        Ok((node, "custom".to_owned()))
    } else {
        let name = preset_name.unwrap_or("id_default_home");
        let node = layout::preset(name).map_err(|err| err.to_string())?;
        Ok((node, name.to_owned()))
    }
}

// =============================================================================
// Dedicated Responsive & Workspace HTML Pages
// =============================================================================

async fn layout_responsive_page() -> Response {
    let html = "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
  <title>Core Layout Responsive Breakpoints</title>\n\
  <style>\n\
    * { box-sizing: border-box; }\n\
    html, body { margin: 0; padding: 0; width: 100%; max-width: 100%; overflow-x: hidden; font-family: sans-serif; }\n\
    .workspace { display: grid; grid-template-columns: 1fr 2fr 1fr; gap: 8px; width: 100%; padding: 8px; }\n\
    .pane { min-width: 0; border: 1px solid #444; padding: 8px; overflow-wrap: anywhere; }\n\
    .mobile-nav { display: none; padding: 6px; gap: 6px; border-bottom: 1px solid #444; }\n\
    @media (max-width: 639px) {\n\
      .workspace { display: block; }\n\
      .mobile-nav { display: flex; flex-wrap: wrap; }\n\
    }\n\
  </style>\n\
</head>\n\
<body>\n\
  <nav class=\"mobile-nav\" aria-label=\"Mobile Pages\">\n\
    <button type=\"button\">Explore</button>\n\
    <button type=\"button\">Stream</button>\n\
    <button type=\"button\">Discover</button>\n\
    <button type=\"button\">Apps</button>\n\
    <button type=\"button\">QOTD</button>\n\
  </nav>\n\
  <main class=\"workspace\">\n\
    <section class=\"pane\" data-slot=\"stream\">Stream</section>\n\
    <section class=\"pane\" data-slot=\"explore_graph\">Explore + Graph</section>\n\
    <section class=\"pane\" data-slot=\"discover\">Discover</section>\n\
  </main>\n\
</body>\n\
</html>\n"
        .to_owned();
    html_nosniff(StatusCode::OK, html)
}

async fn layout_workspace_page() -> Response {
    let html = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Core Layout Workspace Session Pool</title>
  <style>
    .hidden { display: none; }
    roc-wasm-app { display: block; max-width: 100%; overflow: auto; }
  </style>
</head>
<body>
  <header>
    <button id="preset-home" type="button">Home Preset</button>
    <button id="preset-single" type="button">Single Preset</button>
    <button id="tick-bg" type="button">Tick Background</button>
  </header>
  <main>
    <section id="pane-a">
      <h2>Pane A</h2>
      <span id="pane-a-count">0</span>
      <button id="pane-a-inc" type="button">Increment A</button>
      <roc-wasm-app id="pane-a-wasm" app="asteroids" slot="pane-a" page-id="workspace" session-id="sess-pane-a-001" mode="embed" caps="layout.self time.tick" src="/apps/asteroids-web.wasm"><noscript>Semantic fallback for Pane A (asteroids).</noscript></roc-wasm-app>
    </section>
    <section id="pane-b">
      <h2>Pane B</h2>
      <span id="pane-b-status">foreground</span>
      <roc-wasm-app id="pane-b-wasm" app="default-view" slot="pane-b" page-id="workspace" session-id="sess-pane-b-001" mode="embed" caps="layout.self" src="/apps/default-view-web.wasm"><noscript>Semantic fallback for Pane B (default-view).</noscript></roc-wasm-app>
    </section>
  </main>
  <script type="module">
    import { defaultSessionPool, WasmSessionPool } from '/static/roc-web-wasm/embed.mjs';

    const paneASid = 'sess-pane-a-001';
    const paneBSid = 'sess-pane-b-001';
    const paneAEl = document.getElementById('pane-a');
    const paneAWasm = document.getElementById('pane-a-wasm');
    const paneBWasm = document.getElementById('pane-b-wasm');
    const countEl = document.getElementById('pane-a-count');
    const paneBStatusEl = document.getElementById('pane-b-status');

    let currentPreset = 'id_default_home';
    let lastSolvedRects = [];
    let paneAInputs = 0;
    const freshMountCounts = new Map();
    const pendingOps = new Set();

    function trackOp(promise) {
      pendingOps.add(promise);
      promise.finally(() => pendingOps.delete(promise));
      return promise;
    }

    function persistSession(sessionId, appId, slotId, status) {
      return trackOp(
        fetch('/api/sessions', {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({
            session_id: sessionId,
            app_id: appId,
            slot_id: slotId,
            page_id: 'workspace',
            mode: 'embed',
            status,
          }),
        }).catch(() => {}),
      );
    }

    function solvePreset(preset) {
      return trackOp(
        fetch('/api/layout/solve', {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({
            preset,
            width: window.innerWidth || 1280,
            height: window.innerHeight || 800,
          }),
        })
          .then((resp) => (resp.ok ? resp.json() : null))
          .then((data) => {
            if (data && Array.isArray(data.rects)) {
              lastSolvedRects = data.rects;
            }
          })
          .catch(() => {}),
      );
    }

    function trackElement(el, sid) {
      const alreadyReady = el.sessionState === 'ready' && defaultSessionPool.has(sid);
      if (alreadyReady) {
        freshMountCounts.set(sid, Math.max(freshMountCounts.get(sid) ?? 0, 1));
      }
      let resolveReady = null;
      let rejectReady = null;
      const promise = alreadyReady
        ? Promise.resolve(el)
        : new Promise((resolve, reject) => {
            resolveReady = resolve;
            rejectReady = reject;
          });
      el.addEventListener('roc-wasm-ready', (ev) => {
        const reused = Boolean(ev.detail && ev.detail.reused);
        if (!reused) {
          freshMountCounts.set(sid, (freshMountCounts.get(sid) ?? 0) + 1);
        } else if (!freshMountCounts.has(sid)) {
          freshMountCounts.set(sid, 1);
        }
        if (resolveReady) {
          const fn = resolveReady;
          resolveReady = null;
          fn(el);
        }
      });
      el.addEventListener('roc-wasm-error', (ev) => {
        if (rejectReady) {
          const fn = rejectReady;
          rejectReady = null;
          fn(new Error(ev.detail?.error || `Failed to mount ${sid}`));
        }
      });
      return promise;
    }

    function getDescriptor(sid) {
      return defaultSessionPool.listSessions().find((s) => s.sessionId === sid) ?? null;
    }

    function renderCounters() {
      const desc = getDescriptor(paneASid);
      const ticks = desc?.tickCount ?? 0;
      if (countEl) {
        countEl.textContent = String(paneAInputs + ticks);
      }
      const isBg = desc?.status === 'background';
      if (paneAEl) {
        paneAEl.classList.toggle('hidden', isBg);
      }
      if (paneBStatusEl) {
        paneBStatusEl.textContent = isBg ? 'foreground (pane-a background)' : 'foreground';
      }
    }

    const readyPromise = Promise.all([
      trackElement(paneAWasm, paneASid),
      trackElement(paneBWasm, paneBSid),
    ]).then(() => {
      renderCounters();
      persistSession(paneASid, 'asteroids', 'pane-a', 'foreground');
      persistSession(paneBSid, 'default-view', 'pane-b', 'foreground');
      solvePreset(currentPreset);
      return true;
    });

    document.getElementById('pane-a-inc')?.addEventListener('click', () => {
      paneAWasm.sendInput(' ', 1);
      paneAInputs += 1;
      renderCounters();
    });

    document.getElementById('preset-single')?.addEventListener('click', () => {
      currentPreset = 'single';
      paneAWasm.background();
      renderCounters();
      solvePreset('single');
      persistSession(paneASid, 'asteroids', 'pane-a', 'background');
    });

    document.getElementById('tick-bg')?.addEventListener('click', () => {
      defaultSessionPool.tickBackground(Date.now(), {
        onlyBackground: true,
        respectInterval: false,
      });
      renderCounters();
    });

    document.getElementById('preset-home')?.addEventListener('click', () => {
      currentPreset = 'id_default_home';
      paneAWasm.foreground();
      renderCounters();
      solvePreset('id_default_home');
      persistSession(paneASid, 'asteroids', 'pane-a', 'foreground');
    });

    window.__idWorkspace = Object.freeze({
      ready: readyPromise,
      whenIdle: async () => {
        await readyPromise;
        await Promise.all([...pendingOps]);
      },
      isRealSessionPool: () => WasmSessionPool.isSessionPool(defaultSessionPool),
      getPreset: () => currentPreset,
      getSolvedSlots: () => lastSolvedRects,
      getPaneState: (sid = paneASid) => {
        const desc = getDescriptor(sid);
        return {
          inPool: defaultSessionPool.has(sid),
          sessionId: desc?.sessionId ?? null,
          appId: desc?.appId ?? null,
          status: desc?.status ?? null,
          background: desc?.status === 'background',
          tickCount: desc?.tickCount ?? 0,
          inputCount: sid === paneASid ? paneAInputs : 0,
          restartCount: Math.max(0, (freshMountCounts.get(sid) ?? 0) - 1),
          snapshot: defaultSessionPool.has(sid) ? defaultSessionPool.getSnapshot(sid) : null,
          viewLen: defaultSessionPool.has(sid) ? defaultSessionPool.getView(sid).length : 0,
        };
      },
    });
  </script>
</body>
</html>
"#
    .to_owned();
    html_nosniff(StatusCode::OK, html)
}

// =============================================================================
// Layout Introspect & Workspace API (`/api/layout/{introspect,workspace}`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct LayoutIntrospectReq {
    tier: u8,
    #[serde(default)]
    grants: Vec<String>,
    slot_id: Option<String>,
    own_rect: Option<Value>,
}

async fn api_layout_introspect(
    State(state): State<AppState>,
    Json(req): Json<LayoutIntrospectReq>,
) -> Response {
    let tier = match req.tier {
        0 => IntrospectionTier::SelfOnly,
        1 => IntrospectionTier::Page,
        2 => IntrospectionTier::Pages,
        3 => IntrospectionTier::Background,
        _ => {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_tier" }),
            );
        }
    };

    // Tier 0 is pure/messageless (`layout.self`) and always available even with empty grants.
    let mut effective_grants: Vec<&str> = Vec::with_capacity(req.grants.len() + 1);
    effective_grants.push(CAP_LAYOUT_SELF);
    for g in &req.grants {
        effective_grants.push(g.as_str());
    }

    let allowed = tier_allowed(tier, effective_grants.iter().copied());
    match tier {
        IntrospectionTier::SelfOnly => {
            let slot_id = req.slot_id.unwrap_or_else(|| "slot-self".to_owned());
            let own_rect = req
                .own_rect
                .unwrap_or_else(|| json!({ "x": 0, "y": 0, "w": 480, "h": 360 }));
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "tier": 0,
                    "own_rect": own_rect,
                    "own_tree": { "kind": "Leaf", "slot_id": slot_id },
                }),
            )
        }
        IntrospectionTier::Page => {
            if !allowed {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({
                        "ok": false,
                        "cap_denied": true,
                        "required": "layout.inspect.page",
                    }),
                );
            }
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "tier": 1,
                    "slots": [
                        { "slot_id": "slot-main", "app_id": "obsidian", "width": 960, "height": 900, "focused": true },
                        { "slot_id": "slot-side", "app_id": "irc", "width": 480, "height": 900, "focused": false }
                    ],
                }),
            )
        }
        IntrospectionTier::Pages => {
            if !allowed {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({
                        "ok": false,
                        "cap_denied": true,
                        "required": "layout.inspect.pages",
                    }),
                );
            }
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "tier": 2,
                    "pages": [
                        { "page_id": "workspace", "preset": "id_default_home", "slot_count": 5 },
                        { "page_id": "games", "preset": "quarters", "slot_count": 4 }
                    ],
                }),
            )
        }
        IntrospectionTier::Background => {
            if !allowed {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({
                        "ok": false,
                        "cap_denied": true,
                        "required": "layout.inspect.background",
                        "excluded_from_wildcard": true,
                    }),
                );
            }
            let lc = &state.default_home.routes_state().layout_caps;
            let bg_sessions: Vec<Value> = lc
                .workspace_bg_sessions
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .map(WorkspaceBgSession::to_json)
                .collect();
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "tier": 3,
                    "background_sessions": bg_sessions,
                }),
            )
        }
    }
}

#[derive(Debug, Deserialize)]
struct ViewportIn {
    #[serde(default)]
    x: u32,
    #[serde(default)]
    y: u32,
    w: Option<u32>,
    h: Option<u32>,
    width: Option<u32>,
    height: Option<u32>,
}

impl ViewportIn {
    fn to_rect(&self) -> Rect {
        Rect::new(
            self.x,
            self.y,
            self.w.or(self.width).unwrap_or(1440),
            self.h.or(self.height).unwrap_or(900),
        )
    }
}

#[derive(Debug, Deserialize)]
struct LayoutWorkspaceReq {
    preset: Option<String>,
    tree: Option<Value>,
    mode: Option<String>,
    viewport: Option<ViewportIn>,
}

async fn api_layout_workspace(
    State(state): State<AppState>,
    Json(req): Json<LayoutWorkspaceReq>,
) -> Response {
    let (node, preset_name) = match resolve_layout_node(req.tree.as_ref(), req.preset.as_deref()) {
        Ok(res) => res,
        Err(err) => {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": err, "rects": [] }),
            );
        }
    };
    let rect = req
        .viewport
        .as_ref()
        .map_or_else(|| Rect::new(0, 0, 1440, 900), ViewportIn::to_rect);
    let slots = layout::solve(&node, rect);
    let rects = slots_to_rects_json(&slots);

    let comp_mode = match req.mode.as_deref() {
        Some("integrate") => CompositionMode::Integrate,
        _ => CompositionMode::Embed,
    };
    let parent_caps: BTreeSet<String> = ["layout.self", "embed.slot"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let child_caps: BTreeSet<String> = ["time.tick", "http.fetch"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let parent_prof = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_caps);
    let child_prof = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);
    let outcome = evaluate(comp_mode, &parent_prof, &child_prof, &PROVIDER_REGISTRY);

    let lc = &state.default_home.routes_state().layout_caps;
    let sessions: Vec<Value> = {
        let mut guard = lc
            .workspace_bg_sessions
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        for sess in guard.iter_mut() {
            sess.ticks += 1;
            sess.last_activity_ms += 50;
        }
        guard.iter().map(WorkspaceBgSession::to_json).collect()
    };

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "preset": preset_name,
            "mode": match comp_mode {
                CompositionMode::Embed => "embed",
                CompositionMode::Integrate => "integrate",
            },
            "host_pure": outcome.parent_effective.is_pure(),
            "rects": rects,
            "sessions": sessions,
        }),
    )
}

// =============================================================================
// Capabilities & Permissions APIs (`/api/caps/*`, backed by real `id-caps`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct CapSideInput {
    #[serde(default)]
    capabilities: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CapsComposeReq {
    mode: String,
    parent: CapSideInput,
    child: CapSideInput,
}

async fn api_caps_compose(Json(req): Json<CapsComposeReq>) -> Response {
    let mode = match req.mode.as_str() {
        "embed" => CompositionMode::Embed,
        "integrate" => CompositionMode::Integrate,
        _ => {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_composition_mode" }),
            );
        }
    };
    let parent_set: BTreeSet<String> = req.parent.capabilities.into_iter().collect();
    let child_set: BTreeSet<String> = req.child.capabilities.into_iter().collect();
    let parent_prof = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_set);
    let child_prof = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_set);
    let outcome = evaluate(mode, &parent_prof, &child_prof, &PROVIDER_REGISTRY);

    let parent_caps_vec: Vec<String> = outcome.parent_effective.all().into_iter().collect();
    let child_caps_vec: Vec<String> = outcome.child_effective.all().into_iter().collect();

    match mode {
        CompositionMode::Embed => json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "mode": "embed",
                "parent_effective": {
                    "is_pure": outcome.parent_effective.is_pure(),
                    "capabilities": parent_caps_vec,
                },
                "child_effective": {
                    "is_pure": outcome.child_effective.is_pure(),
                    "capabilities": child_caps_vec,
                },
                "unified": Value::Null,
                "allow_direct_ipc": outcome.allow_direct_ipc,
            }),
        ),
        CompositionMode::Integrate => {
            let unified_caps: Vec<String> = outcome
                .unified
                .as_ref()
                .map(|u| u.all().into_iter().collect())
                .unwrap_or_default();
            let unified_disclosure: Vec<Value> = outcome
                .unified_disclosure
                .unwrap_or_default()
                .into_iter()
                .map(|class_id| {
                    let cls = resolve_cap_class(class_id);
                    json!({
                        "class_id": cls.id,
                        "sentence": cls.message.unwrap_or(cls.id),
                    })
                })
                .collect();
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "mode": "integrate",
                    "parent_effective": {
                        "is_pure": outcome.parent_effective.is_pure(),
                        "capabilities": parent_caps_vec,
                    },
                    "child_effective": {
                        "is_pure": outcome.child_effective.is_pure(),
                        "capabilities": child_caps_vec,
                    },
                    "unified": unified_caps,
                    "unified_disclosure": unified_disclosure,
                    "allow_direct_ipc": outcome.allow_direct_ipc,
                }),
            )
        }
    }
}

#[derive(Debug, Deserialize)]
struct CrossBoundaryCallReq {
    mode: String,
    from: Option<String>,
    to: Option<String>,
    capability: Option<String>,
}

async fn api_caps_cross_boundary_call(Json(req): Json<CrossBoundaryCallReq>) -> Response {
    let mode = match req.mode.as_str() {
        "embed" => CompositionMode::Embed,
        "integrate" => CompositionMode::Integrate,
        _ => {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": "invalid_composition_mode" }),
            );
        }
    };
    let from = req.from.as_deref().unwrap_or("child");
    let to = req.to.as_deref().unwrap_or("parent");
    let cap = req.capability.as_deref().unwrap_or("ipc.call");
    match check_cross_boundary_call(mode, from, to, cap) {
        Ok(()) => json_nosniff(StatusCode::OK, json!({ "ok": true, "delivered": true })),
        Err(refusal) => json_nosniff(
            StatusCode::FORBIDDEN,
            json!({
                "ok": false,
                "cap_denied": true,
                "code": refusal.code,
            }),
        ),
    }
}

#[derive(Debug, Deserialize)]
struct CapsNoticeReq {
    #[serde(default)]
    baseline: Vec<String>,
    #[serde(default)]
    requested: Vec<String>,
    #[serde(default)]
    optional: Vec<String>,
    /// The manifest's declared `http.fetch` sources (#18746),
    /// disclosed on the notice before any grant.
    #[serde(default)]
    fetch_sources: Vec<HttpFetchSource>,
    policy: Option<String>,
    world_name: Option<String>,
}

async fn api_caps_notice(Json(req): Json<CapsNoticeReq>) -> Response {
    let baseline_names: BTreeSet<String> = req.baseline.into_iter().collect();
    let requested_names: BTreeSet<String> = req.requested.into_iter().collect();
    let optional_names: BTreeSet<String> = req.optional.into_iter().collect();
    let empty_opt = BTreeSet::new();
    let empty_lb: BTreeSet<&str> = BTreeSet::new();

    let baseline_classes = cap_diff::message_set(&PROVIDER_REGISTRY, &baseline_names, &empty_opt);
    let requested_classes =
        cap_diff::message_set(&PROVIDER_REGISTRY, &requested_names, &optional_names);
    let diff = compare(&baseline_classes, &requested_classes);

    let policy = req.policy.as_deref().unwrap_or("deny");
    let world_name = req.world_name.as_deref().unwrap_or("world");
    let notice = notice_for_diff(
        world_name,
        &PROVIDER_REGISTRY,
        &requested_names,
        &optional_names,
        &empty_lb,
        &diff,
        &req.fetch_sources,
        policy,
    );
    let honesty_line = honesty_line_for_policy(policy);

    let client_side: Vec<Value> = notice
        .client_side
        .iter()
        .map(|l| {
            json!({
                "class_id": l.class,
                "sentence": l.message,
                "deniable": l.deniable,
                "load_bearing": l.load_bearing,
            })
        })
        .collect();
    let server_side: Vec<Value> = notice
        .server_side
        .iter()
        .map(|l| {
            json!({
                "class_id": l.class,
                "sentence": l.message,
                "deniable": l.deniable,
                "load_bearing": l.load_bearing,
            })
        })
        .collect();

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "delta_count": diff.new_classes.len(),
            "client_side": client_side,
            "server_side": server_side,
            "fetch_sources": notice.fetch_source_lines(),
            "default_choice": Value::Null,
            "choices": ["ConnectOnce", "ConnectAndRemember", "DontConnect"],
            "honesty_line": honesty_line,
        }),
    )
}

async fn api_caps_client_catalog() -> Response {
    let entries: Vec<&str> = CLIENT_CATALOG_ENTRIES.iter().map(|m| m.name).collect();
    json_nosniff(StatusCode::OK, json!({ "ok": true, "entries": entries }))
}

#[derive(Debug, Deserialize)]
struct TwoKeyCheckReq {
    capability: String,
    #[serde(default)]
    world_grant: bool,
    #[serde(default)]
    local_user_opt_in: bool,
    policy: Option<String>,
}

async fn api_caps_two_key_check(Json(req): Json<TwoKeyCheckReq>) -> Response {
    let is_client = PROVIDER_REGISTRY
        .get(&req.capability)
        .is_some_and(|m| m.side == ProviderSide::Client)
        || req.capability.starts_with("client.");
    if is_client && req.policy.as_deref() == Some("grant-on-use") {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({
                "ok": false,
                "allowed": false,
                "gate": "grant_on_use_forbidden_for_client",
            }),
        );
    }
    if !req.world_grant {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({
                "ok": false,
                "allowed": false,
                "gate": "missing_world_grant",
            }),
        );
    }
    if !req.local_user_opt_in {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({
                "ok": false,
                "allowed": false,
                "gate": "missing_local_user_opt_in",
            }),
        );
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "allowed": true,
            "gate": "both_keys_satisfied",
        }),
    )
}

#[derive(Debug, Deserialize)]
struct CapsClassifyReq {
    capability: String,
}

const fn format_purity(p: PurityClass) -> &'static str {
    match p {
        PurityClass::Pure => "Pure",
        PurityClass::Impure(ImpurityKind::Nondeterministic) => "Impure(Nondeterministic)",
        PurityClass::Impure(ImpurityKind::AmbientRead) => "Impure(AmbientRead)",
        PurityClass::Impure(ImpurityKind::StateWrite) => "Impure(StateWrite)",
        PurityClass::Impure(ImpurityKind::ExternalIo) => "Impure(ExternalIo)",
        PurityClass::Impure(ImpurityKind::CrossAppBridge) => "Impure(CrossAppBridge)",
        PurityClass::Impure(ImpurityKind::Unknown) => "Impure(Unknown)",
    }
}

async fn api_caps_classify(Json(req): Json<CapsClassifyReq>) -> Response {
    let purity = PROVIDER_REGISTRY.purity_for_name(&req.capability);
    let cap_class = PROVIDER_REGISTRY.class_for_name(&req.capability);
    let manifest = PROVIDER_REGISTRY.get(&req.capability);
    let is_client = manifest.is_some_and(|m| m.side == ProviderSide::Client);
    let subsumed_by_wildcard =
        cap_class.id != CLASS_UNKNOWN && !is_sensor_cap(&req.capability) && !is_client;
    let disclosing = cap_class.message.is_some();

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "cap": req.capability,
            "class_id": cap_class.id,
            "purity": format_purity(purity),
            "disclosing": disclosing,
            "subsumed_by_wildcard": subsumed_by_wildcard,
            "sentence": cap_class.message,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct LibraryGateReq {
    #[serde(default)]
    platform_surface: Vec<String>,
    #[serde(default)]
    world_requested: Vec<String>,
    #[serde(default)]
    transitive_reqs: Vec<String>,
    #[serde(default)]
    discovered_used: Vec<String>,
}

const fn subreason_priority(sr: GateSubreason) -> u8 {
    match sr {
        GateSubreason::UnknownRequirement => 0,
        GateSubreason::VersionMismatch => 1,
        GateSubreason::NotOnPlatform => 2,
        GateSubreason::NotRequested => 3,
        GateSubreason::DeclarationMismatch => 4,
        GateSubreason::UnverifiedProvenance => 5,
    }
}

async fn api_caps_library_gate(Json(req): Json<LibraryGateReq>) -> Response {
    let transitive_requirements: Vec<PlatformRequirement> = req
        .transitive_reqs
        .iter()
        .map(|name| PlatformRequirement {
            name: name.clone(),
            version_pin: None,
        })
        .collect();

    let record = ResolutionRecord {
        importing_world: "world".to_owned(),
        library_name: "imported-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "manifest-hash".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: Vec::new(),
        transitive_requirements,
        checked_surface: Some(CheckedSurface {
            platform: "selected-platform".to_owned(),
            catalog_version: "3".to_owned(),
        }),
        outcome: ResolutionOutcome::Resolved,
    };

    let inputs = GateInputs {
        platform_surface: req.platform_surface.into_iter().collect(),
        world_requested: req.world_requested.into_iter().collect(),
        discovered_used: req.discovered_used.into_iter().collect(),
        require_checked: true,
    };

    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    match verdict.outcome {
        GateOutcome::Accepted => json_nosniff(
            StatusCode::OK,
            json!({ "ok": true, "code": "ok", "excess": [] }),
        ),
        GateOutcome::Refused(failures) => {
            // Per-capability priority deduplication so a capability missing from BOTH
            // platform_surface and world_requested reports its highest-priority subreason.
            let mut dedup: BTreeMap<String, GateSubreason> = BTreeMap::new();
            let mut failures_json = Vec::with_capacity(failures.len());
            for failure in &failures {
                for entry in &failure.excess {
                    dedup
                        .entry(entry.name.clone())
                        .and_modify(|existing| {
                            if subreason_priority(failure.subreason) < subreason_priority(*existing)
                            {
                                *existing = failure.subreason;
                            }
                        })
                        .or_insert(failure.subreason);
                }
                failures_json.push(json!({
                    "subreason": failure.subreason.as_str(),
                    "excess": failure.excess.iter().map(|e| json!({
                        "name": e.name,
                        "detail": e.detail,
                    })).collect::<Vec<_>>(),
                    "remedy": failure.remedy,
                }));
            }
            let excess: Vec<Value> = dedup
                .into_iter()
                .map(|(cap, sr)| {
                    json!({
                        "capability": cap,
                        "subreason": sr.as_str(),
                    })
                })
                .collect();
            json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({
                    "ok": false,
                    "code": IMPORT_REQUIREMENT_UNMET,
                    "excess": excess,
                    "failures": failures_json,
                }),
            )
        }
        GateOutcome::ResolutionRefused(refusal) => json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "code": IMPORT_REQUIREMENT_UNMET,
                "resolution_refused": format!("{refusal:?}"),
                "excess": [],
            }),
        ),
    }
}

// =============================================================================
// Offline Draft Sync (`GET|POST /api/drafts/sync`, #17070)
// =============================================================================

#[derive(Debug, Deserialize)]
struct DraftSyncQuery {
    #[serde(rename = "docId", alias = "doc_id")]
    doc_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DraftSyncPostReq {
    #[serde(rename = "docId", alias = "doc_id")]
    doc_id: String,
    content: String,
}

async fn api_drafts_sync_post(
    State(state): State<AppState>,
    Json(req): Json<DraftSyncPostReq>,
) -> Response {
    let lc = &state.default_home.routes_state().layout_caps;
    lc.synced_drafts
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(req.doc_id.clone(), req.content.clone());
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "docId": req.doc_id,
            "content": req.content,
        }),
    )
}

async fn api_drafts_sync_get(
    State(state): State<AppState>,
    Query(query): Query<DraftSyncQuery>,
) -> Response {
    let doc_id = query.doc_id.unwrap_or_else(|| "note-17070".to_owned());
    let lc = &state.default_home.routes_state().layout_caps;
    let content = lc
        .synced_drafts
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&doc_id)
        .cloned();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "docId": doc_id,
            "content": content,
        }),
    )
}
