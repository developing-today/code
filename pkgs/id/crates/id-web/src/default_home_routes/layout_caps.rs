//! Responsive & Workspace layout HTML pages, Tier 0–3 layout introspection,
//! workspace session pool API, real `id-caps` purity/composition/notice/two-key/
//! classify/library-gate APIs, and `#17070` offline draft sync.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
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
    self, CAP_LAYOUT_SELF, IntrospectionTier, LayoutNode, Rect, ResolvedSlot, SessionStatus,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;

use super::NS_LAYOUT_CAPS;
use super::apps_common::{html_nosniff, json_nosniff};
use super::viewers_media::is_valid_wasm_app_slug;

const MAX_API_LAYOUT_DEPTH: usize = 16;

#[derive(Debug, Deserialize)]
struct RawAppManifest {
    app: Option<RawAppSection>,
    platforms: Option<RawPlatformsSection>,
}

#[derive(Debug, Deserialize)]
struct RawAppSection {
    purity: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawPlatformsSection {
    purity: Option<String>,
    #[serde(default)]
    permissions: Vec<String>,
}

/// Parsed capability metadata from a discovered `pkgs/id/apps/<app>/app.toml`.
#[derive(Debug, Clone)]
pub(crate) struct DiscoveredAppManifest {
    /// Declared purity string (`"pure"` or `"impure"`), if present.
    pub declared_purity: Option<String>,
    /// Declared capability names from `[platforms].permissions`.
    pub permissions: Vec<String>,
}

fn read_manifest_file(path: &std::path::Path) -> Option<DiscoveredAppManifest> {
    let text = std::fs::read_to_string(path).ok()?;
    let parsed: RawAppManifest = toml::from_str(&text).ok()?;
    let declared_purity = parsed
        .platforms
        .as_ref()
        .and_then(|p| p.purity.clone())
        .or_else(|| parsed.app.and_then(|a| a.purity));
    let permissions = parsed.platforms.map(|p| p.permissions).unwrap_or_default();
    Some(DiscoveredAppManifest {
        declared_purity,
        permissions,
    })
}

/// Discover and parse `<app_id>/app.toml` on disk (confined to `ID_APPS_DIR` when set).
pub(crate) fn discover_app_manifest(app_id: &str) -> Option<DiscoveredAppManifest> {
    if !is_valid_wasm_app_slug(app_id) {
        return None;
    }
    if let Some(dir) = std::env::var_os("ID_APPS_DIR").filter(|v| !v.is_empty()) {
        let base = PathBuf::from(dir);
        let base_real = std::fs::canonicalize(&base).ok()?;
        let cand = base_real.join(app_id).join("app.toml");
        if let Ok(cand_real) = std::fs::canonicalize(&cand)
            && cand_real.starts_with(&base_real)
            && cand_real.is_file()
        {
            return read_manifest_file(&cand_real);
        }
        return None;
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(
            cwd.join("pkgs")
                .join("id")
                .join("apps")
                .join(app_id)
                .join("app.toml"),
        );
        candidates.push(cwd.join("apps").join(app_id).join("app.toml"));
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(5) {
            candidates.push(ancestor.join("apps").join(app_id).join("app.toml"));
            candidates.push(
                ancestor
                    .join("pkgs")
                    .join("id")
                    .join("apps")
                    .join(app_id)
                    .join("app.toml"),
            );
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(pkgs_id_dir) = manifest_dir.parent().and_then(|p| p.parent()) {
        candidates.push(pkgs_id_dir.join("apps").join(app_id).join("app.toml"));
    }

    for path in candidates {
        if let Some(manifest) = read_manifest_file(&path) {
            return Some(manifest);
        }
    }
    None
}

fn profile_from_manifest(
    manifest: Option<&DiscoveredAppManifest>,
) -> (CapabilityProfile, Vec<String>) {
    if let Some(m) = manifest {
        let perm_set: BTreeSet<String> = m
            .permissions
            .iter()
            .filter_map(|p| {
                let base = p.split(':').next().unwrap_or(p).trim();
                (!base.is_empty()).then(|| base.to_owned())
            })
            .collect();
        let mut prof = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &perm_set);
        if m.declared_purity
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case("impure"))
            && prof.is_pure()
        {
            prof.certified = false;
        }
        let sorted_caps: Vec<String> = perm_set.into_iter().collect();
        (prof, sorted_caps)
    } else {
        // Fail closed as impure for any unknown/undiscovered app without an `app.toml`.
        let unk: BTreeSet<String> = std::iter::once("<unknown>".to_owned()).collect();
        (
            CapabilityProfile::from_names(&PROVIDER_REGISTRY, &unk),
            Vec::new(),
        )
    }
}

/// Evaluate the real `id-caps` [`CapabilityProfile`] for `app_id` from its
/// discovered `app.toml` manifest (failing closed as impure if missing).
pub(crate) fn app_capability_profile(app_id: &str) -> CapabilityProfile {
    let manifest = discover_app_manifest(app_id);
    profile_from_manifest(manifest.as_ref()).0
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutCapsStateSnap {
    #[serde(default)]
    page_presets: BTreeMap<String, String>,
    #[serde(default)]
    synced_drafts: BTreeMap<String, String>,
    #[serde(default)]
    stream_replies: BTreeMap<String, Vec<Value>>,
}

/// Per-`AppState` mutable state for workspace presets, discovered app manifests,
/// synced drafts, and cross-app stream D3 reply backlinks.
#[derive(Debug, Default)]
pub(crate) struct LayoutCapsState {
    /// Active preset name per `page_id`, updated by `POST /api/layout/workspace`.
    page_presets: RwLock<BTreeMap<String, String>>,
    /// Cached parsed `app.toml` metadata keyed by `app_id` (ephemeral read-through disk cache).
    manifest_cache: RwLock<BTreeMap<String, Option<DiscoveredAppManifest>>>,
    synced_drafts: RwLock<BTreeMap<String, String>>,
    stream_replies: RwLock<BTreeMap<String, Vec<Value>>>,
}

impl LayoutCapsState {
    /// Snapshot this state namespace as JSON bytes for ACID persistence (excluding disk `manifest_cache`).
    pub(crate) fn snapshot_json_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let page_presets = self
            .page_presets
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let synced_drafts = self
            .synced_drafts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let stream_replies = self
            .stream_replies
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        serde_json::to_vec(&LayoutCapsStateSnap {
            page_presets,
            synced_drafts,
            stream_replies,
        })
    }

    /// Hydrate this state namespace from persisted JSON bytes.
    pub(crate) fn from_persisted_bytes(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let snap: LayoutCapsStateSnap = serde_json::from_slice(bytes)?;
        Ok(Self {
            page_presets: RwLock::new(snap.page_presets),
            manifest_cache: RwLock::new(BTreeMap::new()),
            synced_drafts: RwLock::new(snap.synced_drafts),
            stream_replies: RwLock::new(snap.stream_replies),
        })
    }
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

    fn cached_app_profile(&self, app_id: &str) -> (CapabilityProfile, Vec<String>) {
        if let Some(cached) = self
            .manifest_cache
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(app_id)
        {
            return profile_from_manifest(cached.as_ref());
        }
        let discovered = discover_app_manifest(app_id);
        let result = profile_from_manifest(discovered.as_ref());
        self.manifest_cache
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(app_id.to_owned(), discovered);
        result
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
#[serde(deny_unknown_fields)]
struct LayoutIntrospectReq {
    tier: u8,
    #[serde(default)]
    grants: Vec<String>,
    requester: Option<String>,
    slot_id: Option<String>,
    own_rect: Option<Value>,
}

const fn session_status_label(status: SessionStatus) -> &'static str {
    match status {
        SessionStatus::Foreground => "foreground",
        SessionStatus::Background => "background",
        SessionStatus::Detached => "detached",
        SessionStatus::Destroyed => "destroyed",
    }
}

async fn api_layout_introspect(
    State(state): State<AppState>,
    Json(req): Json<LayoutIntrospectReq>,
) -> Response {
    let Some(tier) = IntrospectionTier::from_u8(req.tier) else {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_tier" }),
        );
    };

    // Tier 0 is pure/messageless (`layout.self`) and always available even with empty grants.
    let mut effective_grants: Vec<&str> = Vec::with_capacity(req.grants.len() + 1);
    effective_grants.push(CAP_LAYOUT_SELF);
    for g in &req.grants {
        effective_grants.push(g.as_str());
    }

    let sessions = state.default_home.snapshot_sessions();
    let req_id_opt = req
        .requester
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let slot_match_id = req
        .slot_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|sid| {
            sessions
                .iter()
                .find(|s| s.slot_id.as_deref() == Some(sid))
                .map(|s| s.session_id.as_str())
        });
    let first_fg_id = sessions
        .iter()
        .find(|s| s.status == SessionStatus::Foreground)
        .map_or("", |s| s.session_id.as_str());

    let requester_session_id = if let Some(explicit) = req_id_opt {
        explicit
    } else if let Some(matched) = slot_match_id {
        matched
    } else if tier == IntrospectionTier::SelfOnly && req.slot_id.is_some() {
        ""
    } else {
        first_fg_id
    };

    let view = match layout::inspect_sessions(
        tier,
        effective_grants.iter().copied(),
        requester_session_id,
        &sessions,
    ) {
        Ok(v) => v,
        Err(_err) => {
            return match tier {
                IntrospectionTier::Page => json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({
                        "ok": false,
                        "error": "cap_denied",
                        "cap_denied": true,
                        "required": "layout.inspect.page",
                    }),
                ),
                IntrospectionTier::Pages => json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({
                        "ok": false,
                        "error": "cap_denied",
                        "cap_denied": true,
                        "required": "layout.inspect.pages",
                    }),
                ),
                IntrospectionTier::Background => json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({
                        "ok": false,
                        "error": "cap_denied",
                        "cap_denied": true,
                        "required": "layout.inspect.background",
                        "excluded_from_wildcard": true,
                    }),
                ),
                IntrospectionTier::SelfOnly => json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({
                        "ok": false,
                        "error": "cap_denied",
                        "cap_denied": true,
                        "required": "layout.self",
                    }),
                ),
            };
        }
    };

    let lc = &state.default_home.routes_state().layout_caps;
    match tier {
        IntrospectionTier::SelfOnly => {
            let slot_id = req
                .slot_id
                .or_else(|| view.self_session.as_ref().and_then(|s| s.slot_id.clone()))
                .unwrap_or_else(|| "slot-self".to_owned());
            let own_rect = view.self_session.as_ref().map_or_else(
                || {
                    req.own_rect
                        .unwrap_or_else(|| json!({ "x": 0, "y": 0, "w": 0, "h": 0 }))
                },
                |s| {
                    json!({
                        "x": s.rect.x,
                        "y": s.rect.y,
                        "w": s.rect.width,
                        "h": s.rect.height,
                    })
                },
            );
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
            let slots: Vec<Value> = view
                .slots
                .unwrap_or_default()
                .into_iter()
                .map(|s| {
                    json!({
                        "session_id": s.session_id,
                        "slot_id": s.slot_id.unwrap_or_else(|| s.session_id.clone()),
                        "app_id": s.app_id,
                        "width": s.rect.width,
                        "height": s.rect.height,
                        "focused": s.focused,
                    })
                })
                .collect();
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "tier": 1,
                    "page_id": view.page_id,
                    "slots": slots,
                }),
            )
        }
        IntrospectionTier::Pages => {
            let presets = lc
                .page_presets
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            let pages: Vec<Value> = view
                .pages
                .unwrap_or_default()
                .into_iter()
                .map(|(page_id, list)| {
                    let preset = presets
                        .get(&page_id)
                        .map_or("id_default_home", String::as_str);
                    json!({
                        "page_id": page_id,
                        "preset": preset,
                        "slot_count": list.len(),
                    })
                })
                .collect();
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "tier": 2,
                    "pages": pages,
                }),
            )
        }
        IntrospectionTier::Background => {
            let bg_sessions: Vec<Value> = view
                .background
                .unwrap_or_default()
                .into_iter()
                .map(|s| {
                    let (_, app_caps) = lc.cached_app_profile(&s.app_id);
                    json!({
                        "session_id": s.session_id,
                        "app_id": s.app_id,
                        "state": session_status_label(s.status),
                        "ticks": s.tick_count.unwrap_or(0),
                        "last_activity_ms": s.last_active_at.unwrap_or(0),
                        "unread_count": 0u64,
                        "granted_cap_classes": app_caps,
                        "escalated": s.escalated.unwrap_or(false),
                    })
                })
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
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
struct LayoutWorkspaceReq {
    preset: Option<String>,
    tree: Option<Value>,
    mode: Option<String>,
    viewport: Option<ViewportIn>,
    host_app: Option<String>,
    page_id: Option<String>,
    child_apps: Option<Vec<String>>,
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
    let host_app = req
        .host_app
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("layout");
    let page_id = req
        .page_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("workspace");

    let lc = &state.default_home.routes_state().layout_caps;
    {
        lc.page_presets
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(page_id.to_owned(), preset_name.clone());
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_LAYOUT_CAPS)
        .await
    {
        return resp;
    }

    let live_sessions = match state.default_home.tick_active_sessions().await {
        Ok(s) => s,
        Err(err) => {
            tracing::error!(error = %err, "failed to tick active host sessions");
            return json_nosniff(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "ok": false, "error": "persistence_failed" }),
            );
        }
    };

    // Determine hosted child apps strictly from explicit `child_apps`, solved tree slots,
    // or active host sessions — NEVER hardcoded capability sets.
    let mut hosted_apps: Vec<String> = Vec::new();
    let mut seen_apps: BTreeSet<String> = BTreeSet::new();
    if let Some(ref explicit_children) = req.child_apps
        && !explicit_children.is_empty()
    {
        for app in explicit_children {
            let trimmed = app.trim();
            if !trimmed.is_empty() && seen_apps.insert(trimmed.to_owned()) {
                hosted_apps.push(trimmed.to_owned());
            }
        }
    } else {
        for slot in &slots {
            let app = slot.app_id.trim();
            if !app.is_empty() && app != "app" && seen_apps.insert(app.to_owned()) {
                hosted_apps.push(app.to_owned());
            }
        }
        if hosted_apps.is_empty() {
            for sess in &live_sessions {
                if sess.status != SessionStatus::Destroyed
                    && !sess.app_id.is_empty()
                    && seen_apps.insert(sess.app_id.clone())
                {
                    hosted_apps.push(sess.app_id.clone());
                }
            }
        }
    }

    let (parent_prof, _) = lc.cached_app_profile(host_app);
    let mut effective_parent = parent_prof;
    for child_app in &hosted_apps {
        let (child_prof, _) = lc.cached_app_profile(child_app);
        let outcome = evaluate(
            comp_mode,
            &effective_parent,
            &child_prof,
            &PROVIDER_REGISTRY,
        );
        effective_parent = outcome.parent_effective;
    }

    let sessions: Vec<Value> = live_sessions
        .iter()
        .filter(|s| s.status != SessionStatus::Destroyed)
        .map(|s| {
            let (_, app_caps) = lc.cached_app_profile(&s.app_id);
            json!({
                "session_id": s.session_id,
                "app_id": s.app_id,
                "state": session_status_label(s.status),
                "ticks": s.tick_count,
                "last_activity_ms": s.last_active_at,
                "page_id": s.page_id,
                "slot_id": s.slot_id,
                "is_pure": s.is_pure,
                "escalated": s.escalated,
                "granted_cap_classes": app_caps,
            })
        })
        .collect();

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "preset": preset_name,
            "mode": match comp_mode {
                CompositionMode::Embed => "embed",
                CompositionMode::Integrate => "integrate",
            },
            "host_app": host_app,
            "hosted_apps": hosted_apps,
            "host_pure": effective_parent.is_pure(),
            "rects": rects,
            "sessions": sessions,
        }),
    )
}

// =============================================================================
// Capabilities & Permissions APIs (`/api/caps/*`, backed by real `id-caps`)
// =============================================================================

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CapSideInput {
    #[serde(default)]
    capabilities: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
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
                "error": "cap_denied",
                "cap_denied": true,
                "code": refusal.code,
            }),
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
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

// Descriptive input for a diagnostic gate, not authenticated certification or
// runtime authority. Production analyzer/provenance wiring remains deferred.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LibraryGateReq {
    #[serde(default)]
    platform_surface: Vec<String>,
    #[serde(default)]
    world_requested: Vec<String>,
    #[serde(default)]
    transitive_reqs: Vec<String>,
    #[serde(default)]
    discovered_used: Vec<String>,
    #[serde(default)]
    discovered_used_certified: bool,
}

const fn subreason_priority(sr: GateSubreason) -> u8 {
    match sr {
        GateSubreason::UnknownRequirement => 0,
        GateSubreason::VersionMismatch => 1,
        GateSubreason::NotOnPlatform => 2,
        GateSubreason::NotRequested => 3,
        GateSubreason::DeclarationMismatch => 4,
        GateSubreason::UncertifiedUsedSet => 5,
        GateSubreason::UnverifiedProvenance => 6,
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
        discovered_used_certified: req.discovered_used_certified,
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
#[serde(deny_unknown_fields)]
struct DraftSyncQuery {
    #[serde(rename = "docId", alias = "doc_id")]
    doc_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftSyncPostReq {
    #[serde(rename = "docId", alias = "doc_id")]
    doc_id: String,
    content: String,
}

async fn api_drafts_sync_post(
    State(state): State<AppState>,
    Json(req): Json<DraftSyncPostReq>,
) -> Response {
    {
        let lc = &state.default_home.routes_state().layout_caps;
        lc.synced_drafts
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(req.doc_id.clone(), req.content.clone());
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_LAYOUT_CAPS)
        .await
    {
        return resp;
    }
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
    let doc_id = query.doc_id.unwrap_or_else(|| "untitled".to_owned());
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    #[test]
    fn api_and_snapshot_structs_reject_unknown_fields() {
        let cases: &[(&str, Result<(), serde_json::Error>)] = &[
            (
                "LayoutCapsStateSnap",
                serde_json::from_str::<LayoutCapsStateSnap>(r#"{"page_presets":{},"rogue":1}"#)
                    .map(|_| ()),
            ),
            (
                "LayoutIntrospectReq",
                serde_json::from_str::<LayoutIntrospectReq>(r#"{"tier":0,"rogue":true}"#)
                    .map(|_| ()),
            ),
            (
                "ViewportIn",
                serde_json::from_str::<ViewportIn>(r#"{"w":1280,"h":720,"rogue":1}"#).map(|_| ()),
            ),
            (
                "LayoutWorkspaceReq",
                serde_json::from_str::<LayoutWorkspaceReq>(r#"{"preset":"quarters","rogue":true}"#)
                    .map(|_| ()),
            ),
            (
                "CapSideInput",
                serde_json::from_str::<CapSideInput>(r#"{"capabilities":["layout.self"],"rogue":1}"#)
                    .map(|_| ()),
            ),
            (
                "CapsComposeReq",
                serde_json::from_str::<CapsComposeReq>(
                    r#"{"mode":"embed","parent":{"capabilities":[]},"child":{"capabilities":[]},"rogue":1}"#,
                )
                .map(|_| ()),
            ),
            (
                "CrossBoundaryCallReq",
                serde_json::from_str::<CrossBoundaryCallReq>(r#"{"mode":"embed","rogue":1}"#)
                    .map(|_| ()),
            ),
            (
                "CapsNoticeReq",
                serde_json::from_str::<CapsNoticeReq>(r#"{"baseline":[],"requested":[],"rogue":1}"#)
                    .map(|_| ()),
            ),
            (
                "TwoKeyCheckReq",
                serde_json::from_str::<TwoKeyCheckReq>(
                    r#"{"capability":"client.file.read","world_grant":true,"local_user_opt_in":true,"rogue":1}"#,
                )
                .map(|_| ()),
            ),
            (
                "CapsClassifyReq",
                serde_json::from_str::<CapsClassifyReq>(r#"{"capability":"http.fetch","rogue":1}"#)
                    .map(|_| ()),
            ),
            (
                "LibraryGateReq",
                serde_json::from_str::<LibraryGateReq>(r#"{"platform_surface":[],"rogue":1}"#)
                    .map(|_| ()),
            ),
            (
                "DraftSyncQuery",
                serde_json::from_str::<DraftSyncQuery>(r#"{"docId":"d1","rogue":1}"#).map(|_| ()),
            ),
            (
                "DraftSyncPostReq",
                serde_json::from_str::<DraftSyncPostReq>(
                    r#"{"docId":"d1","content":"hi","rogue":1}"#,
                )
                .map(|_| ()),
            ),
        ];
        for (name, res) in cases {
            let err = res
                .as_ref()
                .expect_err(&format!("{name} must reject unknown fields"));
            assert!(
                err.to_string().contains("unknown field"),
                "{name}: unexpected error: {err}"
            );
        }
    }

    #[test]
    fn raw_app_manifest_remains_open_for_unrelated_toml_sections() {
        let parsed: RawAppManifest = toml::from_str(
            "[package]\nname = \"demo\"\n[app]\npurity = \"pure\"\nextra = true\n[platforms]\npermissions = [\"layout.self\"]\n",
        )
        .unwrap();
        assert_eq!(
            parsed.app.and_then(|a| a.purity).as_deref(),
            Some("pure")
        );
    }
}
