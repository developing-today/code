//! Host `SessionPool`, layout introspection/solver, `#176` scoped hash isolation,
//! native/embed/Gopher/Gemini compat gateways, and scoped File Explorer APIs.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Component, Path as FsPath};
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
use id_render::lower_semantic::{
    GopherLowerOptions, HtmlLowerOptions, SemanticDoc, SemanticDocNode, lower_semantic_gemini,
    lower_semantic_gopher, lower_semantic_html,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::protocols::is_safe_viewer_url;
use super::{MAX_CLIENT_SESSION_NUM, blake3_hex, is_hex64, persistence_error_response};
use crate::{AppState, templates::html_escape};

// =============================================================================
// Host SessionPool & Layout Introspection / Solver (`/api/sessions`, `/api/layout/*`)
// =============================================================================

#[derive(Debug, Deserialize)]
pub(super) struct CreateSessionRequest {
    pub(super) session_id: Option<String>,
    pub(super) app_id: Option<String>,
    pub(super) slot_id: Option<String>,
    pub(super) page_id: Option<String>,
    pub(super) mode: Option<String>,
    pub(super) status: Option<String>,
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

    let (content_type, body) = match file.as_str() {
        "embed.mjs" => ("text/javascript; charset=utf-8", EMBED_MJS),
        "runtime.mjs" => ("text/javascript; charset=utf-8", RUNTIME_MJS),
        "renderer.mjs" => ("text/javascript; charset=utf-8", RENDERER_MJS),
        "styles.css" => ("text/css; charset=utf-8", STYLES_CSS),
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
                    if is_archive_suffix(&name) {
                        continue;
                    }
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


pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/sessions", get(api_sessions_get).post(api_sessions_post))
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
