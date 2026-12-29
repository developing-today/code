//! Host `SessionPool`, layout introspection/solver, `#176` scoped hash isolation,
//! native/embed/Gopher/Gemini compat gateways, and scoped File Explorer APIs.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::ErrorKind;
use std::path::{Component, Path as FsPath, PathBuf};
use std::sync::PoisonError;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use id_core::layout::{self, Breakpoint, IntrospectionTier, Rect, SessionStatus};
use id_core::world_presentation::{
    self, SemanticAction, SemanticNode, SemanticSurface, WorldSurface,
};
use id_render::lower_semantic::{
    GopherLowerOptions, HtmlLowerOptions, SemanticDoc, SemanticDocAction, SemanticDocNode,
    lower_semantic_gemini, lower_semantic_gopher, lower_semantic_html,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{MAX_CLIENT_SESSION_NUM, blake3_hex, is_hex64, persistence_error_response};
use crate::{AppState, templates::html_escape};

// =============================================================================
// Host SessionPool & Layout Introspection / Solver (`/api/sessions`, `/api/layout/*`)
// =============================================================================

#[derive(Debug, Default, Deserialize)]
pub(super) struct CreateSessionRequest {
    pub(super) session_id: Option<String>,
    pub(super) app_id: Option<String>,
    pub(super) slot_id: Option<String>,
    pub(super) page_id: Option<String>,
    pub(super) mode: Option<String>,
    pub(super) status: Option<String>,
    pub(super) x: Option<u32>,
    pub(super) y: Option<u32>,
    pub(super) width: Option<u32>,
    pub(super) height: Option<u32>,
    pub(super) focused: Option<bool>,
    pub(super) escalated: Option<bool>,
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
        Ok(view) => (StatusCode::OK, Json(json!({ "ok": true, "view": view }))),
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

/// Raw view snapshot produced by executing a discovered app guest in Wasmtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeAppView {
    /// Canonical discovered app identifier from `app.toml`.
    pub app_id: String,
    /// Human-readable display name from `app.toml`.
    pub title: String,
    /// Raw guest view output (`semantic/1`, `screen/1`, `text/1`, or plain text).
    pub raw_view: String,
}

/// Host execution seam backing `/native/{app}`, `/embed/{app}`, and
/// `/compat/{gopher,gemini}/{app}/*`.
pub trait NativeAppExecutor: std::fmt::Debug + Send + Sync {
    /// Returns `true` iff `app_id` is discovered and declares support for
    /// `platform_id` (`"roc-html"`, `"roc-gopher"`, or `"roc-gemini"`).
    fn supports_app(&self, app_id: &str, platform_id: &str) -> bool;

    /// Execute `view()` on the app's Wasmtime instance.
    ///
    /// Returns `None` if `app_id` is unknown or unsupported on `platform_id`.
    fn render_view(&self, app_id: &str, platform_id: &str)
    -> Option<Result<NativeAppView, String>>;

    /// Execute stateful `update(1, input)` + `view()` on the app's Wasmtime instance.
    fn apply_input(
        &self,
        app_id: &str,
        platform_id: &str,
        input: &str,
    ) -> Option<Result<NativeAppView, String>>;

    /// Execute `update(1, input)` + `view()` on a fresh ephemeral `WorldInstance`
    /// instantiated from the cached compiled `Sandbox` (used for stateless GET
    /// query/selector navigation without mutating shared app state).
    fn render_with_transient_input(
        &self,
        app_id: &str,
        platform_id: &str,
        input: &str,
    ) -> Option<Result<NativeAppView, String>>;
}

fn strict_app_slug(raw: &str) -> Option<&str> {
    if raw.is_empty()
        || raw.len() > 64
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    Some(raw)
}

fn not_found_html(app: &str) -> Response {
    let safe_app = html_escape(app);
    (
        StatusCode::NOT_FOUND,
        Html(format!(
            "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
             <title>Not Found — {safe_app}</title></head>\n<body>\n\
             <main><h1>404 Not Found</h1><p>Unknown or unsupported app: {safe_app}</p></main>\n\
             </body>\n</html>\n"
        )),
    )
        .into_response()
}

fn bad_gateway_html(app: &str, detail: &str) -> Response {
    let safe_app = html_escape(app);
    let safe_detail = html_escape(detail);
    (
        StatusCode::BAD_GATEWAY,
        Html(format!(
            "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
             <title>App Execution Error — {safe_app}</title></head>\n<body>\n\
             <main><h1>502 App Execution Error</h1><p>{safe_detail}</p></main>\n\
             </body>\n</html>\n"
        )),
    )
        .into_response()
}

fn value_to_attr_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn convert_semantic_node(node: &SemanticNode) -> SemanticDocNode {
    match node {
        SemanticNode::TextFragment(s) => SemanticDocNode::Text(s.clone()),
        SemanticNode::Element(el) => SemanticDocNode::Element {
            kind: el.kind.clone(),
            attrs: el
                .attrs
                .iter()
                .map(|(k, v)| (k.clone(), value_to_attr_string(v)))
                .collect(),
            text: el.text.clone(),
            children: el.children.iter().map(convert_semantic_node).collect(),
        },
    }
}

fn convert_semantic_action(action: &SemanticAction) -> SemanticDocAction {
    SemanticDocAction {
        id: action.id.clone(),
        action: action.action.clone(),
        label: action.label.clone(),
    }
}

fn semantic_surface_to_render_doc(surface: &SemanticSurface) -> SemanticDoc {
    SemanticDoc {
        title: surface.title.clone(),
        root: convert_semantic_node(&surface.root),
        actions: surface
            .actions
            .iter()
            .map(convert_semantic_action)
            .collect(),
    }
}

fn parse_native_form_input(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    for pair in trimmed.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let dk = urlencoding::decode(&k.replace('+', " "))
                .map_or_else(|_| k.to_owned(), std::borrow::Cow::into_owned);
            let dv = urlencoding::decode(&v.replace('+', " "))
                .map_or_else(|_| v.to_owned(), std::borrow::Cow::into_owned);
            pairs.push((dk, dv));
        }
    }
    if pairs.is_empty() {
        return urlencoding::decode(&trimmed.replace('+', " "))
            .map_or_else(|_| trimmed.to_owned(), std::borrow::Cow::into_owned);
    }
    if let Some((_, val)) = pairs
        .iter()
        .find(|(k, v)| k == "input" && !v.trim().is_empty())
    {
        return val.trim().to_owned();
    }
    if let Some((_, act)) = pairs
        .iter()
        .find(|(k, v)| k == "action" && !v.trim().is_empty())
    {
        let extras: Vec<&str> = pairs
            .iter()
            .filter(|(k, v)| k != "action" && !v.trim().is_empty())
            .map(|(_, v)| v.trim())
            .collect();
        if extras.is_empty() {
            return act.trim().to_owned();
        }
        return format!("{} {}", act.trim(), extras.join(" "));
    }
    if let Some((_, val)) = pairs
        .iter()
        .find(|(k, v)| (k == "command" || k == "move") && !v.trim().is_empty())
    {
        return val.trim().to_owned();
    }
    pairs
        .iter()
        .filter_map(|(_, v)| {
            let t = v.trim();
            (!t.is_empty()).then_some(t)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn render_native_view_html(view: &NativeAppView) -> String {
    let safe_app = html_escape(&view.app_id);
    let safe_title = html_escape(&view.title);
    let body_html = match world_presentation::parse_surface(&view.raw_view) {
        Ok(Some(WorldSurface::Semantic(surface))) => {
            let doc = semantic_surface_to_render_doc(&surface);
            lower_semantic_html(
                &doc,
                &HtmlLowerOptions {
                    action_route: format!("/native/{}", view.app_id),
                    full_document: false,
                    wasm_embed_script: None,
                },
            )
        }
        Ok(Some(other)) => format!(
            "<pre class=\"id-text-surface\">{}</pre>\n\
             <form method=\"post\" action=\"/native/{safe_app}\" aria-label=\"App Input Form\">\n\
               <label for=\"native-input\">Input</label>\n\
               <input id=\"native-input\" name=\"input\" type=\"text\" value=\"\" aria-label=\"Input\">\n\
               <button type=\"submit\">Send</button>\n\
             </form>",
            html_escape(&other.text_projection()),
        ),
        Ok(None) | Err(_) => format!(
            "<pre class=\"id-text-surface\">{}</pre>\n\
             <form method=\"post\" action=\"/native/{safe_app}\" aria-label=\"App Input Form\">\n\
               <label for=\"native-input\">Input</label>\n\
               <input id=\"native-input\" name=\"input\" type=\"text\" value=\"\" aria-label=\"Input\">\n\
               <button type=\"submit\">Send</button>\n\
             </form>",
            html_escape(&view.raw_view),
        ),
    };
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
         <title>{safe_title} — Native Semantic HTML5</title>\n\
         </head>\n<body>\n\
         <header>\n\
           <nav aria-label=\"App Navigation\">\n\
             <a href=\"/\">Home</a>\n\
             <a href=\"/native/{safe_app}\">Native</a>\n\
             <a href=\"/compat/gopher/{safe_app}/\">Gopher</a>\n\
             <a href=\"/compat/gemini/{safe_app}/\">Gemini</a>\n\
           </nav>\n\
           <h1>{safe_title}</h1>\n\
         </header>\n\
         <main data-id-surface=\"semantic-native\" data-app=\"{safe_app}\">\n{body_html}\n</main>\n\
         </body>\n</html>\n"
    )
}

#[derive(Debug, Deserialize)]
struct NativeAppQuery {
    url: Option<String>,
}

async fn native_app_get(
    State(state): State<AppState>,
    Path(app): Path<String>,
    Query(query): Query<NativeAppQuery>,
) -> Response {
    let Some(clean) = strict_app_slug(&app) else {
        return not_found_html(&app);
    };
    let Some(executor) = state.default_home.native_app_executor() else {
        return not_found_html(clean);
    };
    let app_slug = clean.to_owned();
    let url_param = query.url;
    let exec_result = tokio::task::spawn_blocking(move || {
        if let Some(raw_url) = url_param {
            let trimmed = raw_url.trim();
            if app_slug == "html-viewer" {
                let attr_safe = html_escape(trimmed);
                let cmd = format!("sanitize <a href=\"{attr_safe}\">Submitted Link</a>");
                executor.render_with_transient_input(&app_slug, "roc-html", &cmd)
            } else {
                let cmd = format!("open {trimmed}");
                executor.render_with_transient_input(&app_slug, "roc-html", &cmd)
            }
        } else {
            executor.render_view(&app_slug, "roc-html")
        }
    })
    .await;

    match exec_result {
        Ok(Some(Ok(view))) => {
            (StatusCode::OK, Html(render_native_view_html(&view))).into_response()
        }
        Ok(Some(Err(err))) => {
            tracing::error!(app = %clean, error = %err, "native app Wasmtime render failed");
            bad_gateway_html(clean, &err)
        }
        Ok(None) => not_found_html(clean),
        Err(err) => {
            tracing::error!(app = %clean, error = %err, "native app blocking task failed");
            bad_gateway_html(clean, "native app task failed")
        }
    }
}

async fn native_app_post(
    State(state): State<AppState>,
    Path(app): Path<String>,
    raw: Bytes,
) -> Response {
    let Some(clean) = strict_app_slug(&app) else {
        return not_found_html(&app);
    };
    let Some(executor) = state.default_home.native_app_executor() else {
        return not_found_html(clean);
    };
    let app_slug = clean.to_owned();
    let guest_input = parse_native_form_input(&raw);
    let exec_result = tokio::task::spawn_blocking(move || {
        executor.apply_input(&app_slug, "roc-html", &guest_input)
    })
    .await;

    match exec_result {
        Ok(Some(Ok(view))) => {
            (StatusCode::OK, Html(render_native_view_html(&view))).into_response()
        }
        Ok(Some(Err(err))) => {
            tracing::error!(app = %clean, error = %err, "native app Wasmtime input failed");
            bad_gateway_html(clean, &err)
        }
        Ok(None) => not_found_html(clean),
        Err(err) => {
            tracing::error!(app = %clean, error = %err, "native app blocking task failed");
            bad_gateway_html(clean, "native app task failed")
        }
    }
}

async fn embed_app_get(State(state): State<AppState>, Path(app): Path<String>) -> Response {
    let Some(clean) = strict_app_slug(&app) else {
        return not_found_html(&app);
    };
    if let Some(executor) = state.default_home.native_app_executor()
        && !executor.supports_app(clean, "roc-html")
    {
        return not_found_html(clean);
    }
    let mut attrs = BTreeMap::new();
    attrs.insert("kind".to_owned(), "wasm".to_owned());
    attrs.insert("app".to_owned(), clean.to_owned());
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
    (StatusCode::OK, Html(lowered)).into_response()
}

/// Serve strictly allowlisted `roc-web-wasm` browser host assets embedded at compile time
/// for `<roc-wasm-app>` pages (`/embed/{app}` and semantic HTML embed slots).
pub async fn static_roc_web_wasm_handler(Path(file): Path<String>) -> Response {
    const EMBED_MJS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/roc-web-wasm/web/embed.mjs"
    ));
    const RUNTIME_MJS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/roc-web-wasm/web/runtime.mjs"
    ));
    const RENDERER_MJS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/roc-web-wasm/web/renderer.mjs"
    ));
    const STYLES_CSS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/roc-web-wasm/web/styles.css"
    ));
    const HOSTING_CLIENT_MJS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/roc-web-wasm/web/hosting-persistence-client.mjs"
    ));
    const HOSTING_CONSOLE_MJS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/roc-web-wasm/web/hosting-console.mjs"
    ));
    const RUN_REPLAY_MJS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/roc-web-wasm/web/run-replay.mjs"
    ));

    let (content_type, body) = match file.as_str() {
        "embed.mjs" => ("text/javascript; charset=utf-8", EMBED_MJS),
        "runtime.mjs" => ("text/javascript; charset=utf-8", RUNTIME_MJS),
        "renderer.mjs" => ("text/javascript; charset=utf-8", RENDERER_MJS),
        "styles.css" => ("text/css; charset=utf-8", STYLES_CSS),
        "hosting-persistence-client.mjs" => ("text/javascript; charset=utf-8", HOSTING_CLIENT_MJS),
        "hosting-console.mjs" => ("text/javascript; charset=utf-8", HOSTING_CONSOLE_MJS),
        "run-replay.mjs" => ("text/javascript; charset=utf-8", RUN_REPLAY_MJS),
        _ => {
            return (
                StatusCode::NOT_FOUND,
                [(header::X_CONTENT_TYPE_OPTIONS, "nosniff")],
                "not found",
            )
                .into_response();
        }
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response()
}

fn render_compat_gopher_view(view: &NativeAppView) -> String {
    let app = &view.app_id;
    let base_prefix = format!("/compat/gopher/{app}");
    let raw_menu = match world_presentation::parse_surface(&view.raw_view) {
        Ok(Some(WorldSurface::Semantic(surface))) => {
            let doc = semantic_surface_to_render_doc(&surface);
            lower_semantic_gopher(
                &doc,
                &GopherLowerOptions {
                    host: "127.0.0.1".to_owned(),
                    port: 70,
                    base_selector: base_prefix.clone(),
                },
            )
        }
        Ok(Some(other)) => {
            let mut menu = String::new();
            for line in other.text_projection().lines() {
                let _ = write!(menu, "i{line}\tfake\t127.0.0.1\t70\r\n");
            }
            menu.push_str(".\r\n");
            menu
        }
        Ok(None) | Err(_) => {
            let mut menu = String::new();
            for line in view.raw_view.lines() {
                let _ = write!(menu, "i{line}\tfake\t127.0.0.1\t70\r\n");
            }
            menu.push_str(".\r\n");
            menu
        }
    };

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
            let href = if sel.starts_with(&base_prefix) {
                sel.to_owned()
            } else {
                format!("{base_prefix}/{}", sel.trim_start_matches('/'))
            };
            let _ = writeln!(
                items_html,
                "<li><a href=\"{}\">[{link_idx}] {}</a></li>",
                html_escape(&href),
                html_escape(display)
            );
        }
    }
    if link_idx == 0 {
        let _ = writeln!(
            items_html,
            "<li><a href=\"/native/{}\">[1] Open {}</a></li>",
            html_escape(app),
            html_escape(&view.title)
        );
    }
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
         <title>Gopher Gateway — {}</title></head>\n<body>\n\
         <header><nav aria-label=\"Gopher Gateway Navigation\">\
         <a href=\"/\">Home</a> <a href=\"/compat/gopher/{}/\">Root</a>\
         </nav></header>\n<main data-compat=\"gopher\" data-app=\"{}\">\n<h1>Gopher: {}</h1>\n\
         <ul>\n{items_html}</ul>\n</main>\n</body>\n</html>\n",
        html_escape(&view.title),
        html_escape(app),
        html_escape(app),
        html_escape(&view.title)
    )
}

fn render_compat_gemini_view(view: &NativeAppView) -> String {
    let app = &view.app_id;
    let base_prefix = format!("/compat/gemini/{app}");
    let gemtext_body = match world_presentation::parse_surface(&view.raw_view) {
        Ok(Some(WorldSurface::Semantic(surface))) => {
            let doc = semantic_surface_to_render_doc(&surface);
            lower_semantic_gemini(&doc, &base_prefix).body
        }
        Ok(Some(other)) => format!("# {}\n\n{}\n", view.title, other.text_projection()),
        Ok(None) | Err(_) => format!("# {}\n\n{}\n", view.title, view.raw_view),
    };

    let mut body_html = String::new();
    let mut link_idx = 0usize;
    for line in gemtext_body.lines() {
        if let Some(rest) = line.strip_prefix("=> ") {
            link_idx += 1;
            let mut parts = rest.splitn(2, char::is_whitespace);
            let target = parts.next().unwrap_or("/");
            let label = parts
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(target);
            let safe_href = if target.starts_with('/') {
                target.to_owned()
            } else {
                format!("{base_prefix}/{}", target.trim_start_matches('/'))
            };
            let _ = writeln!(
                body_html,
                "<p><a href=\"{}\">[{link_idx}] {}</a></p>",
                html_escape(&safe_href),
                html_escape(label)
            );
        } else if let Some(h) = line.strip_prefix("### ") {
            let _ = writeln!(body_html, "<h4>{}</h4>", html_escape(h));
        } else if let Some(h) = line.strip_prefix("## ") {
            let _ = writeln!(body_html, "<h3>{}</h3>", html_escape(h));
        } else if let Some(h) = line.strip_prefix("# ") {
            let _ = writeln!(body_html, "<h2>{}</h2>", html_escape(h));
        } else if let Some(item) = line.strip_prefix("* ") {
            let _ = writeln!(body_html, "<p>&bull; {}</p>", html_escape(item));
        } else if !line.trim().is_empty() {
            let _ = writeln!(body_html, "<p>{}</p>", html_escape(line));
        }
    }
    if link_idx == 0 {
        let _ = writeln!(
            body_html,
            "<p><a href=\"/native/{}\">[1] Open {}</a></p>",
            html_escape(app),
            html_escape(&view.title)
        );
    }
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
         <title>Gemini Gateway — {}</title></head>\n<body>\n\
         <header><nav aria-label=\"Gemini Gateway Navigation\">\
         <a href=\"/\">Home</a> <a href=\"/compat/gemini/{}/\">Capsule Root</a>\
         </nav></header>\n<main data-compat=\"gemini\" data-app=\"{}\">\n<h1>Gemini: {}</h1>\n\
         {body_html}</main>\n</body>\n</html>\n",
        html_escape(&view.title),
        html_escape(app),
        html_escape(app),
        html_escape(&view.title)
    )
}

fn normalize_compat_selector_input(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('/');
    let stripped = trimmed.strip_prefix("action/").unwrap_or(trimmed).trim();
    urlencoding::decode(&stripped.replace('+', " "))
        .map_or_else(|_| stripped.to_owned(), std::borrow::Cow::into_owned)
}

async fn execute_compat_view(
    state: &AppState,
    app: &str,
    platform_id: &'static str,
    selector_input: Option<String>,
) -> Result<NativeAppView, Box<Response>> {
    let Some(clean) = strict_app_slug(app) else {
        return Err(Box::new(not_found_html(app)));
    };
    let Some(executor) = state.default_home.native_app_executor() else {
        return Err(Box::new(not_found_html(clean)));
    };
    let app_slug = clean.to_owned();
    let exec_result = tokio::task::spawn_blocking(move || match selector_input {
        Some(input) if !input.is_empty() => {
            executor.render_with_transient_input(&app_slug, platform_id, &input)
        }
        _ => executor.render_view(&app_slug, platform_id),
    })
    .await;

    match exec_result {
        Ok(Some(Ok(view))) => Ok(view),
        Ok(Some(Err(err))) => {
            tracing::error!(app = %clean, platform = platform_id, error = %err, "compat app Wasmtime render failed");
            Err(Box::new(bad_gateway_html(clean, &err)))
        }
        Ok(None) => Err(Box::new(not_found_html(clean))),
        Err(err) => {
            tracing::error!(app = %clean, platform = platform_id, error = %err, "compat app blocking task failed");
            Err(Box::new(bad_gateway_html(clean, "compat app task failed")))
        }
    }
}

async fn compat_gopher_root_handler(
    State(state): State<AppState>,
    Path(app): Path<String>,
) -> Response {
    match execute_compat_view(&state, &app, "roc-gopher", None).await {
        Ok(view) => (StatusCode::OK, Html(render_compat_gopher_view(&view))).into_response(),
        Err(resp) => *resp,
    }
}

async fn compat_gopher_selector_handler(
    State(state): State<AppState>,
    Path((app, selector)): Path<(String, String)>,
) -> Response {
    let input = normalize_compat_selector_input(&selector);
    match execute_compat_view(&state, &app, "roc-gopher", Some(input)).await {
        Ok(view) => (StatusCode::OK, Html(render_compat_gopher_view(&view))).into_response(),
        Err(resp) => *resp,
    }
}

async fn compat_gemini_root_handler(
    State(state): State<AppState>,
    Path(app): Path<String>,
) -> Response {
    match execute_compat_view(&state, &app, "roc-gemini", None).await {
        Ok(view) => (StatusCode::OK, Html(render_compat_gemini_view(&view))).into_response(),
        Err(resp) => *resp,
    }
}

async fn compat_gemini_path_handler(
    State(state): State<AppState>,
    Path((app, path)): Path<(String, String)>,
) -> Response {
    let input = normalize_compat_selector_input(&path);
    match execute_compat_view(&state, &app, "roc-gemini", Some(input)).await {
        Ok(view) => (StatusCode::OK, Html(render_compat_gemini_view(&view))).into_response(),
        Err(resp) => *resp,
    }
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

fn walk_confined_path(
    root_real: &FsPath,
    rel: &str,
) -> Result<PathBuf, (StatusCode, &'static str)> {
    let mut partial = root_real.to_path_buf();
    for comp in FsPath::new(rel).components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(seg) => {
                partial.push(seg);
                match std::fs::symlink_metadata(&partial) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() {
                            match std::fs::canonicalize(&partial) {
                                Ok(resolved) if resolved.starts_with(root_real) => {}
                                Ok(_) | Err(_) => {
                                    return Err((StatusCode::FORBIDDEN, "path_traversal_refused"));
                                }
                            }
                        }
                    }
                    Err(err) if err.kind() == ErrorKind::NotFound => {
                        return Err((StatusCode::NOT_FOUND, "not_found"));
                    }
                    Err(_) => {
                        return Err((StatusCode::FORBIDDEN, "path_traversal_refused"));
                    }
                }
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err((StatusCode::FORBIDDEN, "path_traversal_refused"));
            }
        }
    }
    Ok(partial)
}

fn resolve_confined_file(
    root_real: &FsPath,
    rel: &str,
) -> Result<PathBuf, (StatusCode, &'static str)> {
    let candidate = walk_confined_path(root_real, rel)?;
    if candidate == root_real {
        return Err((StatusCode::FORBIDDEN, "path_traversal_refused"));
    }
    let Ok(cand_real) = std::fs::canonicalize(&candidate) else {
        return Err((StatusCode::FORBIDDEN, "path_traversal_refused"));
    };
    if !cand_real.starts_with(root_real) {
        return Err((StatusCode::FORBIDDEN, "path_traversal_refused"));
    }
    if !cand_real.is_file() {
        return Err((StatusCode::NOT_FOUND, "not_found"));
    }
    Ok(cand_real)
}

fn resolve_confined_dir(
    root_real: &FsPath,
    rel: &str,
) -> Result<PathBuf, (StatusCode, &'static str)> {
    let candidate = walk_confined_path(root_real, rel)?;
    let Ok(cand_real) = std::fs::canonicalize(&candidate) else {
        return Err((StatusCode::FORBIDDEN, "path_traversal_refused"));
    };
    if !cand_real.starts_with(root_real) {
        return Err((StatusCode::FORBIDDEN, "path_traversal_refused"));
    }
    Ok(cand_real)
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
    let local_granted = granted && state.default_home.scoped_fs_root.is_some();
    if granted
        && let Some(root) = &state.default_home.scoped_fs_root
        && let Ok(root_real) = std::fs::canonicalize(root)
    {
        let rel_subpath = query.path.as_deref().and_then(|raw| {
            let dec = urlencoding::decode(raw).ok()?;
            let s = dec.as_ref();
            if s.is_empty() || s == "/workspace" || s == "/workspace/" {
                None
            } else {
                Some(s.strip_prefix("/workspace/").unwrap_or(s).to_owned())
            }
        });
        let target_dir = if let Some(rel) = rel_subpath {
            match resolve_confined_dir(&root_real, &rel) {
                Ok(dir) => Some(dir),
                Err((StatusCode::FORBIDDEN, err_code)) => {
                    return (
                        StatusCode::FORBIDDEN,
                        Json(json!({ "ok": false, "error": err_code })),
                    );
                }
                Err(_) => None,
            }
        } else {
            Some(root_real.clone())
        };

        if let Some(dir) = target_dir
            && let Ok(entries) = std::fs::read_dir(&dir)
        {
            let mut names: Vec<String> = entries
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .collect();
            names.sort();
            for name in names {
                if is_archive_suffix(&name) {
                    continue;
                }
                let full = dir.join(&name);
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
            "localGranted": local_granted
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
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": "path_traversal_refused" })),
        );
    }

    let Some(root) = &state.default_home.scoped_fs_root else {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": "scoped_fs_unconfigured" })),
        );
    };
    let Ok(root_real) = std::fs::canonicalize(root) else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": "scoped_fs_unconfigured" })),
        );
    };
    let cand_real = match resolve_confined_file(&root_real, decoded_str) {
        Ok(path) => path,
        Err((status, err_code)) => {
            return (status, Json(json!({ "ok": false, "error": err_code })));
        }
    };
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
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/sessions",
            get(api_sessions_get).post(api_sessions_post),
        )
        .route("/api/layout/inspect", get(api_layout_inspect))
        .route("/api/layout/solve", post(api_layout_solve))
        .route("/api/sandbox-config", get(api_sandbox_config))
        .route("/scope/{scope}/store", post(scope_store_post))
        .route("/scope/{scope}/hash/{hash}", get(scope_hash_redirect))
        .route("/scope/{scope}/file/{alias}", get(scope_file_get))
        .route("/native/{app}", get(native_app_get).post(native_app_post))
        .route("/embed/{app}", get(embed_app_get))
        .route(
            "/static/roc-web-wasm/{file}",
            get(static_roc_web_wasm_handler),
        )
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
        .route("/api/files/list", get(api_files_list))
        .route("/api/files/read", get(api_files_read))
}
